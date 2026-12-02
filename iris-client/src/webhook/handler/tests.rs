use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http::{HeaderValue, Method, Request, StatusCode, header};
use http_body::{Body, Frame};
use http_body_util::Full;
use serde::Deserialize;

use super::{
    Admission, BoxError, DEFAULT_ADMIT_TIMEOUT, DEFAULT_MAX_BODY_BYTES, DEFAULT_NONCE_TIMEOUT,
    Handler, HandlerBuilder, MessageAdmitter, Metrics, SetOnceNonceStore,
    SignatureVersionDiagnostics,
};
use crate::hmac::{
    EMPTY_BODY_SHA256_HEX, IRIS_BODY_SHA256, IRIS_MESSAGE_ID, IRIS_SIGNATURE,
    IRIS_SIGNATURE_VERSION,
};
use crate::webhook::{EventPayload, Message, MessageJson, decode_message};
use crate::webhooksign::sign_with;

const TOKEN: &str = "token";
const VALID_BODY: &str = r#"{"messageId":"webhook-test-message-id","text":"hello","room":"room-1","sender":"tester","userId":"user-1"}"#;
const VALID_ID: &str = "webhook-test-message-id";

#[derive(Default)]
struct Counters {
    requests: AtomicUsize,
    unauthorized: AtomicUsize,
    bad_request: AtomicUsize,
    duplicate: AtomicUsize,
    enqueue_failure: AtomicUsize,
    accepted: AtomicUsize,
    decode_latency_nanos: AtomicUsize,
    handler_duration_calls: AtomicUsize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counts {
    requests: usize,
    unauthorized: usize,
    bad_request: usize,
    duplicate: usize,
    enqueue_failure: usize,
    accepted: usize,
}

const ZERO: Counts = Counts {
    requests: 0,
    unauthorized: 0,
    bad_request: 0,
    duplicate: 0,
    enqueue_failure: 0,
    accepted: 0,
};
const REQUESTED: Counts = Counts {
    requests: 1,
    ..ZERO
};
const UNAUTHORIZED: Counts = Counts {
    unauthorized: 1,
    ..REQUESTED
};
const BAD_REQUEST: Counts = Counts {
    bad_request: 1,
    ..REQUESTED
};
const DUPLICATE: Counts = Counts {
    duplicate: 1,
    ..REQUESTED
};
const ENQUEUE_FAILURE: Counts = Counts {
    enqueue_failure: 1,
    ..REQUESTED
};
const ACCEPTED: Counts = Counts {
    accepted: 1,
    ..REQUESTED
};

impl Counters {
    fn counts(&self) -> Counts {
        Counts {
            requests: self.requests.load(Ordering::SeqCst),
            unauthorized: self.unauthorized.load(Ordering::SeqCst),
            bad_request: self.bad_request.load(Ordering::SeqCst),
            duplicate: self.duplicate.load(Ordering::SeqCst),
            enqueue_failure: self.enqueue_failure.load(Ordering::SeqCst),
            accepted: self.accepted.load(Ordering::SeqCst),
        }
    }
}

struct SharedMetrics(Arc<Counters>);

impl Metrics for SharedMetrics {
    fn observe_request(&self) {
        self.0.requests.fetch_add(1, Ordering::SeqCst);
    }

    fn observe_unauthorized(&self) {
        self.0.unauthorized.fetch_add(1, Ordering::SeqCst);
    }

    fn observe_bad_request(&self) {
        self.0.bad_request.fetch_add(1, Ordering::SeqCst);
    }

    fn observe_duplicate(&self) {
        self.0.duplicate.fetch_add(1, Ordering::SeqCst);
    }

    fn observe_enqueue_failure(&self) {
        self.0.enqueue_failure.fetch_add(1, Ordering::SeqCst);
    }

    fn observe_accepted(&self) {
        self.0.accepted.fetch_add(1, Ordering::SeqCst);
    }

    fn observe_decode_latency(&self, elapsed: Duration) {
        let nanos = usize::try_from(elapsed.as_nanos()).unwrap_or(usize::MAX);
        self.0
            .decode_latency_nanos
            .fetch_add(nanos, Ordering::SeqCst);
    }

    fn observe_handler_duration(&self, _elapsed: Duration) {
        self.0.handler_duration_calls.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy)]
enum Behavior {
    Accept,
    Duplicate,
    Fail,
    Block,
}

type Admitted = Arc<Mutex<Vec<(Message, Bytes)>>>;

#[derive(Clone)]
struct Recorder {
    admitted: Admitted,
    behavior: Behavior,
}

impl MessageAdmitter for Recorder {
    fn admit_message(
        &self,
        message: &Message,
        body: &Bytes,
    ) -> impl Future<Output = Result<Admission, BoxError>> + Send {
        self.admitted
            .lock()
            .expect("admitted")
            .push((message.clone(), body.clone()));
        let behavior = self.behavior;
        async move {
            match behavior {
                Behavior::Accept => Ok(Admission::Accepted),
                Behavior::Duplicate => Ok(Admission::AlreadyAdmitted),
                Behavior::Fail => Err("commit failed".into()),
                Behavior::Block => std::future::pending().await,
            }
        }
    }
}

#[derive(Clone, Copy)]
enum NonceBehavior {
    Memory,
    Fail,
    Stall,
}

type Nonces = Arc<Mutex<HashMap<String, Duration>>>;

#[derive(Clone)]
struct NonceStore {
    seen: Nonces,
    calls: Arc<AtomicUsize>,
    behavior: NonceBehavior,
}

impl SetOnceNonceStore for NonceStore {
    fn is_duplicate(
        &self,
        key: &str,
        ttl: Duration,
    ) -> impl Future<Output = Result<bool, BoxError>> + Send {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let behavior = self.behavior;
        let outcome = match behavior {
            NonceBehavior::Memory => Ok(self
                .seen
                .lock()
                .expect("nonces")
                .insert(key.to_owned(), ttl)
                .is_some()),
            NonceBehavior::Fail | NonceBehavior::Stall => Err(BoxError::from("nonce store down")),
        };
        async move {
            if matches!(behavior, NonceBehavior::Stall) {
                std::future::pending::<()>().await;
            }
            outcome
        }
    }
}

type TestHandler = Handler<Recorder, NonceStore>;
type TestBuilder = HandlerBuilder<Recorder, NonceStore>;

struct Fixture {
    handler: Arc<TestHandler>,
    admitted: Admitted,
    nonces: Nonces,
    nonce_calls: Arc<AtomicUsize>,
    counters: Arc<Counters>,
}

impl Fixture {
    fn with(
        behavior: Behavior,
        nonce: NonceBehavior,
        configure: impl FnOnce(TestBuilder) -> TestBuilder,
    ) -> Self {
        let admitted = Admitted::default();
        let nonces = Nonces::default();
        let nonce_calls = Arc::new(AtomicUsize::new(0));
        let counters = Arc::new(Counters::default());
        let builder = Handler::builder(
            Recorder {
                admitted: Arc::clone(&admitted),
                behavior,
            },
            NonceStore {
                seen: Arc::clone(&nonces),
                calls: Arc::clone(&nonce_calls),
                behavior: nonce,
            },
        )
        .token(TOKEN)
        .metrics(SharedMetrics(Arc::clone(&counters)));
        let handler = configure(builder).build().expect("handler");
        Self {
            handler: Arc::new(handler),
            admitted,
            nonces,
            nonce_calls,
            counters,
        }
    }

    fn new() -> Self {
        Self::with(Behavior::Accept, NonceBehavior::Memory, |builder| builder)
    }

    fn handler_mut(&mut self) -> &mut TestHandler {
        Arc::get_mut(&mut self.handler).expect("unshared handler")
    }

    fn admission_count(&self) -> usize {
        self.admitted.lock().expect("admitted").len()
    }

    fn admissions(&self) -> Vec<(Message, Bytes)> {
        self.admitted.lock().expect("admitted").clone()
    }

    async fn status(&self, request: Request<Full<Bytes>>) -> StatusCode {
        self.handler.handle(request).await
    }

    async fn valid_status_at(&self, nonce: &str, timestamp: i64) -> StatusCode {
        self.status(signed_at(VALID_BODY, VALID_ID, nonce, timestamp))
            .await
    }
}

fn now_ms() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_millis();
    i64::try_from(millis).expect("millis")
}

fn client_request(body: &str, message_id: &str) -> Request<Bytes> {
    Request::builder()
        .method(Method::POST)
        .uri("http://bot.test/webhook/iris")
        .header(IRIS_MESSAGE_ID, message_id)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Bytes::copy_from_slice(body.as_bytes()))
        .expect("request")
}

fn server_request(request: Request<Bytes>) -> Request<Full<Bytes>> {
    let (mut parts, body) = request.into_parts();
    let authority = parts
        .uri
        .authority()
        .expect("authority")
        .as_str()
        .to_owned();
    parts.headers.insert(
        header::HOST,
        HeaderValue::from_str(&authority).expect("host"),
    );
    parts.uri = parts
        .uri
        .path_and_query()
        .expect("path")
        .as_str()
        .parse()
        .expect("origin form");
    Request::from_parts(parts, Full::new(body))
}

fn signed_at(body: &str, message_id: &str, nonce: &str, timestamp: i64) -> Request<Full<Bytes>> {
    let mut request = client_request(body, message_id);
    sign_with(&mut request, TOKEN, &timestamp.to_string(), nonce).expect("sign");
    server_request(request)
}

fn signed(body: &str, message_id: &str, nonce: &str) -> Request<Full<Bytes>> {
    signed_at(body, message_id, nonce, now_ms())
}

fn with_header(
    mut request: Request<Full<Bytes>>,
    name: &http::HeaderName,
    value: &str,
) -> Request<Full<Bytes>> {
    request
        .headers_mut()
        .insert(name, HeaderValue::from_str(value).expect("value"));
    request
}

fn body_with_message_id(message_id: &str) -> String {
    format!(
        r#"{{"messageId":"{message_id}","text":"hello","room":"room-1","sender":"tester","userId":"user-1"}}"#
    )
}

fn unsigned_request() -> Request<Full<Bytes>> {
    Request::builder()
        .method(Method::POST)
        .uri("/webhook/iris")
        .header(header::HOST, "bot.test")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from_static(VALID_BODY.as_bytes())))
        .expect("request")
}

fn get_request() -> Request<Full<Bytes>> {
    Request::builder()
        .method(Method::GET)
        .uri("/webhook/iris")
        .body(Full::new(Bytes::new()))
        .expect("request")
}

#[tokio::test]
async fn validation_rejects_each_transport_and_payload_fault() {
    let mut missing_type = signed(VALID_BODY, VALID_ID, "n-missing-type");
    missing_type.headers_mut().remove(header::CONTENT_TYPE);
    let text_type = with_header(
        signed(VALID_BODY, VALID_ID, "n-text"),
        &header::CONTENT_TYPE,
        "text/plain",
    );
    let attachment = format!(
        r#"{{"messageId":"a-1","text":"hello","room":"room-1","userId":"user-1","attachment":"{}"}}"#,
        "x".repeat(65_537)
    );
    let empty_text = r#"{"text":"","room":"room-1","userId":"user-1"}"#;
    let cases = [
        (get_request(), StatusCode::METHOD_NOT_ALLOWED, REQUESTED),
        (unsigned_request(), StatusCode::UNAUTHORIZED, UNAUTHORIZED),
        (missing_type, StatusCode::UNSUPPORTED_MEDIA_TYPE, REQUESTED),
        (text_type, StatusCode::UNSUPPORTED_MEDIA_TYPE, REQUESTED),
        (
            signed("{", VALID_ID, "n-json"),
            StatusCode::BAD_REQUEST,
            BAD_REQUEST,
        ),
        (
            signed(empty_text, VALID_ID, "n-payload"),
            StatusCode::BAD_REQUEST,
            BAD_REQUEST,
        ),
        (
            signed(&attachment, "a-1", "n-attachment"),
            StatusCode::BAD_REQUEST,
            BAD_REQUEST,
        ),
    ];
    for (request, status, counts) in cases {
        let fixture = Fixture::new();
        assert_eq!(fixture.status(request).await, status);
        assert_eq!(fixture.counters.counts(), counts);
        assert_eq!(fixture.admission_count(), 0);
    }
}

#[tokio::test]
async fn body_limit_rejects_oversized_payload() {
    let limited = Fixture::with(Behavior::Accept, NonceBehavior::Memory, |builder| {
        builder.max_body_bytes(8)
    });
    assert_eq!(
        limited
            .status(signed(VALID_BODY, VALID_ID, "n-large"))
            .await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(limited.counters.counts(), BAD_REQUEST);
    assert_eq!(limited.admission_count(), 0);
}

fn assert_trimmed_envelope(json: &MessageJson) {
    let texts = [
        json.user_id.as_str(),
        json.message_type.as_str(),
        json.route.as_str(),
        json.message_id.as_str(),
        json.chat_log_id.as_str(),
        json.room_type.as_str(),
        json.room_link_id.as_str(),
        json.source_account_id.as_str(),
        json.origin.as_str(),
        json.attachment.as_str(),
    ];
    let expected_texts = [
        " user-1 ",
        "1",
        "default",
        "msg-1",
        "chat-1",
        "OD",
        "room-link",
        "123456789",
        "WRITE",
        r#"{"url":"test"}"#,
    ];
    assert_eq!(texts, expected_texts);
    let numbers = (
        json.source_log_id,
        json.source_created_at_ms,
        json.raw_source_log_id,
        json.source_generation_id,
        json.thread_scope,
        json.is_mine,
    );
    let expected_numbers = (
        Some(1_000_000_000_001),
        1_700_000_000_000,
        Some(1),
        Some(1),
        Some(2),
        Some(true),
    );
    assert_eq!(numbers, expected_numbers);
    assert_eq!(json.thread_id.as_deref(), Some("123"));
}

#[tokio::test]
async fn accepted_request_builds_trimmed_message() {
    let body = r#"{"route":" default ","messageId":" msg-1 ","sourceLogId":1000000000001,"sourceCreatedAtMs":1700000000000,"rawSourceLogId":1,"sourceGenerationId":1,"sourceAccountId":" 123456789 ","text":" hello ","room":" room-1 ","sender":" tester ","userId":" user-1 ","chatLogId":" chat-1 ","roomType":" OD ","roomLinkId":" room-link ","threadId":" 123 ","threadScope":2,"type":" 1 ","isMine":true,"origin":" WRITE ","attachment":"{\"url\":\"test\"}"}"#;
    let fixture = Fixture::with(Behavior::Accept, NonceBehavior::Memory, |builder| {
        builder.token(" token ")
    });
    let mut request = client_request(body, " msg-1 ");
    request.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    sign_with(&mut request, TOKEN, &now_ms().to_string(), "accepted").expect("sign");
    assert_eq!(
        fixture.status(server_request(request)).await,
        StatusCode::OK
    );
    let admissions = fixture.admissions();
    assert_eq!(admissions.len(), 1);
    let (message, admitted_body) = &admissions[0];
    assert_eq!(admitted_body.as_ref(), body.as_bytes());
    assert_eq!(message.msg, " hello ");
    assert_eq!(message.room, " room-1 ");
    assert_eq!(message.sender.as_deref(), Some("tester"));
    assert_trimmed_envelope(&message.json);
    assert_eq!(fixture.counters.counts(), ACCEPTED);
    assert!(fixture.counters.decode_latency_nanos.load(Ordering::SeqCst) > 0);
    assert_eq!(
        fixture
            .counters
            .handler_duration_calls
            .load(Ordering::SeqCst),
        1
    );
}

#[tokio::test]
async fn event_and_observer_payloads_are_preserved() {
    let payload = r#"{"previousDisplayName":"alice","currentDisplayName":"alice2","createdAtMs":1778226335000}"#;
    let cases = [
        format!(
            r#"{{"messageId":"msg-event-1","text":"{{\"type\":\"member_nickname_updated\"}}","room":"room-a","sender":"iris-system","userId":"0","type":"member_nickname_updated","eventPayload":{payload}}}"#
        ),
        format!(
            r#"{{"messageId":"msg-event-1","room":"room-a","sender":"iris-system","userId":"0","type":"member_nickname_updated","eventPayload":{payload}}}"#
        ),
    ];
    for body in cases {
        let fixture = Fixture::new();
        assert_eq!(
            fixture.status(signed(&body, "msg-event-1", "event")).await,
            StatusCode::OK
        );
        let (message, _) = fixture.admissions().remove(0);
        assert_eq!(message.json.message_type, "member_nickname_updated");
        assert_eq!(
            message.json.event_payload.as_ref().map(EventPayload::get),
            Some(payload)
        );
    }
    let observer = r#"{"route":"chatbotgo-observer","messageId":"msg-observer-type-only-1","text":"","room":"room-a","sender":"iris-system","userId":"user-1","type":"0","origin":"MSG"}"#;
    let fixture = Fixture::new();
    assert_eq!(
        fixture
            .status(signed(observer, "msg-observer-type-only-1", "observer"))
            .await,
        StatusCode::OK
    );
    let (message, _) = fixture.admissions().remove(0);
    assert_eq!(
        (
            message.msg.as_str(),
            message.json.route.as_str(),
            message.json.message_type.as_str()
        ),
        ("", "chatbotgo-observer", "0")
    );
}

#[tokio::test]
async fn unsupported_media_and_malformed_body_skip_admission() {
    let fixture = Fixture::new();
    let request = with_header(
        signed(VALID_BODY, VALID_ID, "n1"),
        &header::CONTENT_TYPE,
        "text/plain",
    );
    assert_eq!(
        fixture.status(request).await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        fixture
            .status(signed("{invalid-json", "mid-early", "n2"))
            .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(fixture.admission_count(), 0);
}

#[tokio::test]
async fn durable_admission_outcomes_map_to_statuses_and_metrics() {
    let cases = [
        (Behavior::Accept, StatusCode::OK, ACCEPTED),
        (Behavior::Duplicate, StatusCode::OK, DUPLICATE),
        (
            Behavior::Fail,
            StatusCode::SERVICE_UNAVAILABLE,
            ENQUEUE_FAILURE,
        ),
    ];
    for (behavior, status, counts) in cases {
        let fixture = Fixture::with(behavior, NonceBehavior::Memory, |builder| builder);
        assert_eq!(
            fixture
                .status(signed(VALID_BODY, VALID_ID, "durable"))
                .await,
            status
        );
        assert_eq!(fixture.counters.counts(), counts);
        assert_eq!(fixture.admissions().len(), 1);
        assert_eq!(
            fixture
                .counters
                .handler_duration_calls
                .load(Ordering::SeqCst),
            1
        );
    }
}

#[tokio::test]
async fn closed_handler_rejects_admission() {
    let fixture = Fixture::new();
    fixture.handler.close().await;
    assert_eq!(
        fixture.status(signed(VALID_BODY, VALID_ID, "closed")).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(fixture.admission_count(), 0);
    assert_eq!(fixture.counters.counts(), ENQUEUE_FAILURE);
    for _ in 0..1000 {
        fixture
            .handler
            .close_within(Duration::ZERO)
            .await
            .expect("drained");
    }
}

#[tokio::test]
async fn admission_timeout_returns_unavailable_and_releases_slot() {
    let fixture = Fixture::with(Behavior::Block, NonceBehavior::Memory, |builder| {
        builder.admit_timeout(Duration::from_millis(50))
    });
    let started = Instant::now();
    assert_eq!(
        fixture
            .status(signed(VALID_BODY, VALID_ID, "timeout"))
            .await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(50) && elapsed < Duration::from_millis(550),
        "{elapsed:?}"
    );
    fixture
        .handler
        .close_within(Duration::from_millis(500))
        .await
        .expect("no admission in flight");
}

async fn wait_for_admission(fixture: &Fixture) {
    while fixture.admissions().is_empty() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn close_within_cancels_in_flight_admission_after_grace() {
    let fixture = Fixture::with(Behavior::Block, NonceBehavior::Memory, |builder| builder);
    let handler = Arc::clone(&fixture.handler);
    let request = signed(VALID_BODY, VALID_ID, "close-grace");
    let serving = tokio::spawn(async move { handler.handle(request).await });
    wait_for_admission(&fixture).await;
    assert!(fixture.handler.close_within(Duration::ZERO).await.is_err());
    assert_eq!(
        serving.await.expect("join"),
        StatusCode::SERVICE_UNAVAILABLE
    );
    fixture.handler.close().await;
}

#[tokio::test]
async fn dropped_request_releases_admission_slot() {
    let fixture = Fixture::with(Behavior::Block, NonceBehavior::Memory, |builder| builder);
    let handler = Arc::clone(&fixture.handler);
    let request = signed(VALID_BODY, VALID_ID, "dropped");
    let serving = tokio::spawn(async move { handler.handle(request).await });
    wait_for_admission(&fixture).await;
    serving.abort();
    assert!(serving.await.is_err());
    tokio::time::timeout(Duration::from_secs(1), fixture.handler.close())
        .await
        .expect("close drains after drop");
}

#[tokio::test]
async fn signature_v3_binds_authority_and_single_version() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture
            .status(signed(VALID_BODY, VALID_ID, "nonce-v3-valid"))
            .await,
        StatusCode::OK
    );
    let moved = with_header(
        signed(VALID_BODY, VALID_ID, "nonce-v3-mutated"),
        &header::HOST,
        "other.example",
    );
    assert_eq!(fixture.status(moved).await, StatusCode::UNAUTHORIZED);
    let mut ambiguous = signed(VALID_BODY, VALID_ID, "nonce-ambiguous");
    ambiguous
        .headers_mut()
        .append(IRIS_SIGNATURE_VERSION, HeaderValue::from_static("v3"));
    assert_eq!(fixture.status(ambiguous).await, StatusCode::UNAUTHORIZED);
}

const fn diagnostics(
    v3_validated: u64,
    unknown_rejected: u64,
    malformed_rejected: u64,
) -> SignatureVersionDiagnostics {
    SignatureVersionDiagnostics {
        v3_validated,
        unknown_rejected,
        malformed_rejected,
    }
}

fn with_version(nonce: &str, version: &str) -> Request<Full<Bytes>> {
    with_header(
        signed(VALID_BODY, VALID_ID, nonce),
        &IRIS_SIGNATURE_VERSION,
        version,
    )
}

#[tokio::test]
async fn signature_version_diagnostics_count_fixed_classes() {
    let mut doubled = signed(VALID_BODY, VALID_ID, "nonce-multiple");
    doubled
        .headers_mut()
        .append(IRIS_SIGNATURE_VERSION, HeaderValue::from_static("v3"));
    let cases = [
        (
            with_version("nonce-v2", "v2"),
            StatusCode::UNAUTHORIZED,
            diagnostics(0, 1, 0),
        ),
        (
            signed(VALID_BODY, VALID_ID, "nonce-v3"),
            StatusCode::OK,
            diagnostics(1, 0, 0),
        ),
        (
            with_version("nonce-v99", "v99"),
            StatusCode::UNAUTHORIZED,
            diagnostics(0, 1, 0),
        ),
        (
            with_version("nonce-space", " v2"),
            StatusCode::UNAUTHORIZED,
            diagnostics(0, 0, 1),
        ),
        (doubled, StatusCode::UNAUTHORIZED, diagnostics(0, 0, 1)),
    ];
    for (request, status, expected) in cases {
        let fixture = Fixture::new();
        assert_eq!(fixture.status(request).await, status);
        assert_eq!(fixture.handler.signature_version_diagnostics(), expected);
    }
}

#[test]
fn signature_version_diagnostics_serialize_in_camel_case() {
    let json = serde_json::to_string(&diagnostics(1, 2, 3)).expect("encode");
    assert_eq!(
        json,
        r#"{"v3Validated":1,"unknownRejected":2,"malformedRejected":3}"#
    );
}

#[tokio::test]
async fn replay_window_and_nonce_reuse_reject() {
    let mut fixture = Fixture::new();
    fixture.handler_mut().replay_window = Duration::from_mins(1);
    let minute: i64 = 60_000;
    let expired = fixture
        .valid_status_at("expired", now_ms() - 10 * minute)
        .await;
    assert_eq!(expired, StatusCode::UNAUTHORIZED);
    let near_future = fixture
        .valid_status_at("future-ok", now_ms() + minute / 2)
        .await;
    assert_eq!(near_future, StatusCode::OK);
    let far_future = fixture
        .valid_status_at("future-bad", now_ms() + 10 * minute)
        .await;
    assert_eq!(far_future, StatusCode::UNAUTHORIZED);
    let timestamp = now_ms();
    assert_eq!(
        fixture.valid_status_at("reuse", timestamp).await,
        StatusCode::OK
    );
    assert_eq!(
        fixture.valid_status_at("reuse", timestamp).await,
        StatusCode::UNAUTHORIZED
    );
    let ttls: Vec<Duration> = fixture
        .nonces
        .lock()
        .expect("nonces")
        .values()
        .copied()
        .collect();
    assert!(
        ttls.iter().all(|ttl| *ttl == Duration::from_mins(2)),
        "{ttls:?}"
    );
    assert_eq!(fixture.counters.counts().unauthorized, 3);
}

#[tokio::test]
async fn rejected_body_reserves_nonce_but_rejected_signature_does_not() {
    for body in [r#"{"room":"#, r#"{"text":"hello","userId":"user"}"#] {
        let fixture = Fixture::new();
        let timestamp = now_ms();
        assert_eq!(
            fixture
                .status(signed_at(body, VALID_ID, "rejected-body", timestamp))
                .await,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            fixture
                .status(signed_at(body, VALID_ID, "rejected-body", timestamp))
                .await,
            StatusCode::UNAUTHORIZED
        );
    }
    let fixture = Fixture::new();
    let body = body_with_message_id("body-message-id");
    let timestamp = now_ms();
    let mutated = with_header(
        signed_at(&body, "body-message-id", "identity", timestamp),
        &IRIS_MESSAGE_ID,
        "mutated-message-id",
    );
    assert_eq!(fixture.status(mutated).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        fixture
            .status(signed_at(&body, "body-message-id", "identity", timestamp))
            .await,
        StatusCode::OK
    );
    assert_eq!(
        fixture
            .status(signed_at(&body, "body-message-id", "identity", timestamp))
            .await,
        StatusCode::UNAUTHORIZED
    );
}

type SignatureMutation = fn(&str) -> String;

fn flip_first(signature: &str) -> String {
    let first = if signature.starts_with('0') { '1' } else { '0' };
    format!("{first}{}", &signature[1..])
}

fn flip_last(signature: &str) -> String {
    let last = if signature.ends_with('0') { '1' } else { '0' };
    format!("{}{last}", &signature[..63])
}

#[tokio::test]
async fn bad_signatures_do_not_burn_the_nonce() {
    let mutations: [SignatureMutation; 4] = [
        flip_first,
        flip_last,
        |signature| signature[..63].to_owned(),
        |signature| format!("{signature}0"),
    ];
    for mutate in mutations {
        let fixture = Fixture::new();
        let timestamp = now_ms();
        let forged = signed_at(VALID_BODY, VALID_ID, "nonce-bad-signature", timestamp);
        let signature = forged.headers()[&IRIS_SIGNATURE]
            .to_str()
            .expect("signature")
            .to_owned();
        let forged = with_header(forged, &IRIS_SIGNATURE, &mutate(&signature));
        assert_eq!(fixture.status(forged).await, StatusCode::UNAUTHORIZED);
        let genuine = fixture
            .valid_status_at("nonce-bad-signature", timestamp)
            .await;
        assert_eq!(genuine, StatusCode::OK);
    }
}

#[tokio::test]
async fn forged_body_hash_and_zero_signature_are_unauthorized() {
    let fixture = Fixture::new();
    let mismatch = with_header(
        signed(VALID_BODY, VALID_ID, "sha"),
        &IRIS_BODY_SHA256,
        EMPTY_BODY_SHA256_HEX,
    );
    assert_eq!(fixture.status(mismatch).await, StatusCode::UNAUTHORIZED);
    let zeros = with_header(
        signed(VALID_BODY, VALID_ID, "zeros"),
        &IRIS_SIGNATURE,
        &"0".repeat(64),
    );
    assert_eq!(fixture.status(zeros).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn token_only_and_partial_headers_are_unauthorized() {
    let fixture = Fixture::new();
    let mut token_only = server_request(client_request(VALID_BODY, VALID_ID));
    token_only.headers_mut().insert(
        "x-iris-token",
        HeaderValue::from_static("signed-webhook-secret"),
    );
    assert_eq!(fixture.status(token_only).await, StatusCode::UNAUTHORIZED);
    let mut partial = server_request(client_request(VALID_BODY, VALID_ID));
    partial
        .headers_mut()
        .insert("x-iris-nonce", HeaderValue::from_static("nonce-partial"));
    assert_eq!(fixture.status(partial).await, StatusCode::UNAUTHORIZED);
    assert_eq!(fixture.counters.counts().unauthorized, 2);
}

#[tokio::test]
async fn concurrent_identical_envelopes_admit_once() {
    let fixture = Fixture::new();
    let timestamp = now_ms();
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..16 {
        let handler = Arc::clone(&fixture.handler);
        let request = signed_at(VALID_BODY, VALID_ID, "nonce-concurrent-envelope", timestamp);
        tasks.spawn(async move { handler.handle(request).await });
    }
    let statuses = tasks.join_all().await;
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::OK)
            .count(),
        1
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::UNAUTHORIZED)
            .count(),
        15
    );
}

struct ProbeBody {
    polls: Arc<AtomicUsize>,
    error: Option<BoxError>,
}

impl Body for ProbeBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        Poll::Ready(self.error.take().map(Err))
    }
}

fn with_body(
    request: Request<Full<Bytes>>,
    error: Option<BoxError>,
) -> (Request<ProbeBody>, Arc<AtomicUsize>) {
    let polls = Arc::new(AtomicUsize::new(0));
    let (parts, _) = request.into_parts();
    let body = ProbeBody {
        polls: Arc::clone(&polls),
        error,
    };
    (Request::from_parts(parts, body), polls)
}

#[tokio::test]
async fn header_rejection_never_reads_the_body() {
    let mut missing_id = signed(VALID_BODY, VALID_ID, "nonce-message-id-body");
    missing_id.headers_mut().remove(IRIS_MESSAGE_ID);
    let requests = [
        signed_at(
            VALID_BODY,
            VALID_ID,
            "nonce-expired-body",
            now_ms() - 3_600_000,
        ),
        with_header(
            signed(VALID_BODY, VALID_ID, "nonce-version-body"),
            &IRIS_SIGNATURE_VERSION,
            "v9",
        ),
        missing_id,
    ];
    for request in requests {
        let fixture = Fixture::new();
        let (request, polls) = with_body(request, None);
        assert_eq!(
            fixture.handler.handle(request).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(polls.load(Ordering::SeqCst), 0);
    }
}

#[derive(Debug)]
struct Wrapped(BoxError);

impl std::fmt::Display for Wrapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "read body: {}", self.0)
    }
}

impl std::error::Error for Wrapped {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

#[tokio::test]
async fn body_read_failures_reject_before_nonce_and_admission() {
    let elapsed = || async {
        tokio::time::timeout(Duration::ZERO, std::future::pending::<()>())
            .await
            .expect_err("elapsed")
    };
    let timed_out = || -> BoxError { Box::new(std::io::Error::from(std::io::ErrorKind::TimedOut)) };
    let cases: [(BoxError, StatusCode); 5] = [
        (Box::new(elapsed().await), StatusCode::REQUEST_TIMEOUT),
        (
            Box::new(Wrapped(Box::new(elapsed().await))),
            StatusCode::REQUEST_TIMEOUT,
        ),
        (Box::new(Wrapped(timed_out())), StatusCode::REQUEST_TIMEOUT),
        (
            Box::new(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
            StatusCode::BAD_REQUEST,
        ),
        ("context canceled".into(), StatusCode::BAD_REQUEST),
    ];
    for (error, status) in cases {
        let fixture = Fixture::new();
        let (request, _) = with_body(signed(VALID_BODY, VALID_ID, "body-error"), Some(error));
        assert_eq!(fixture.handler.handle(request).await, status);
        assert_eq!(fixture.admission_count(), 0);
        assert_eq!(fixture.nonce_calls.load(Ordering::SeqCst), 0);
        assert_eq!(fixture.counters.counts(), BAD_REQUEST);
    }
}

#[tokio::test]
async fn message_identity_must_match_between_header_and_body() {
    let over_limit = "a".repeat(257);
    for header_id in [over_limit.as_str(), "message id@invalid"] {
        let fixture = Fixture::new();
        let mut request = client_request(VALID_BODY, VALID_ID);
        sign_with(&mut request, TOKEN, &now_ms().to_string(), "identity").expect("sign");
        let request = with_header(server_request(request), &IRIS_MESSAGE_ID, header_id);
        assert_eq!(fixture.status(request).await, StatusCode::UNAUTHORIZED);
        assert_eq!(fixture.admission_count(), 0);
    }
    let fixture = Fixture::new();
    let padded = r#"{"messageId":" message-1 ","text":"hello","room":"room-1","userId":"user-1"}"#;
    assert_eq!(
        fixture
            .status(signed(padded, " message-1 ", "padded"))
            .await,
        StatusCode::OK
    );
    assert_eq!(fixture.admissions()[0].0.json.message_id, "message-1");
    for id in [
        "a".repeat(256),
        "kakao-log-g1-1000000000001-alerts/main".to_owned(),
    ] {
        let fixture = Fixture::new();
        assert_eq!(
            fixture
                .status(signed(&body_with_message_id(&id), &id, "boundary"))
                .await,
            StatusCode::OK
        );
        assert_eq!(fixture.admissions()[0].0.json.message_id, id);
    }
}

#[tokio::test]
async fn body_message_id_must_match_header() {
    let mismatched = [
        (body_with_message_id("body-message-id"), "header-message-id"),
        (
            r#"{"text":"hello","room":"room-1","sender":"tester","userId":"user-1"}"#.to_owned(),
            " message-v2 ",
        ),
        (
            r#"{"text":"hi","room":"room-1","userId":"user-1","messageId":"canonical-from-body"}"#
                .to_owned(),
            "spoofed-header-id",
        ),
    ];
    for (body, header_id) in mismatched {
        let fixture = Fixture::new();
        assert_eq!(
            fixture.status(signed(&body, header_id, "mismatch")).await,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(fixture.admission_count(), 0);
    }
}

#[tokio::test]
async fn event_payload_cap_is_enforced_inside_the_body_limit() {
    let fixture = Fixture::new();
    let oversized = format!(
        r#"{{"messageId":"evt-1","room":"room-1","userId":"user-1","type":"event","eventPayload":{{"blob":"{}"}}}}"#,
        "a".repeat((256 << 10) + 1)
    );
    assert_eq!(
        fixture
            .status(signed(&oversized, "evt-1", "evt-large"))
            .await,
        StatusCode::BAD_REQUEST
    );
    let within = r#"{"messageId":"evt-ok","room":"room-1","userId":"user-1","type":"event","eventPayload":{"k":"v"}}"#;
    assert_eq!(
        fixture.status(signed(within, "evt-ok", "evt-ok")).await,
        StatusCode::OK
    );
    assert_eq!(fixture.admissions().len(), 1);
}

#[tokio::test]
async fn nonce_store_failures_return_unavailable_without_unauthorized() {
    let failing = Fixture::with(Behavior::Accept, NonceBehavior::Fail, |builder| builder);
    assert_eq!(
        failing
            .status(signed(VALID_BODY, VALID_ID, "nonce-store-error"))
            .await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(failing.nonce_calls.load(Ordering::SeqCst), 1);
    assert_eq!(failing.counters.counts().unauthorized, 0);
    assert_eq!(failing.admission_count(), 0);
    let stalling = Fixture::with(Behavior::Accept, NonceBehavior::Stall, |builder| {
        builder.nonce_timeout(Duration::from_millis(20))
    });
    assert_eq!(
        stalling
            .status(signed(VALID_BODY, VALID_ID, "nonce-store-timeout"))
            .await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(stalling.admission_count(), 0);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PayloadVector {
    name: String,
    payload_json: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorIdentity {
    message_id: String,
}

#[tokio::test]
async fn iris_payload_vectors_round_trip_through_admission() {
    let vectors: Vec<PayloadVector> = serde_json::from_str(include_str!(
        "../../../../webhook/testdata/webhook_payload_vectors.json"
    ))
    .expect("vectors");
    assert!(!vectors.is_empty());
    for vector in vectors {
        let identity: VectorIdentity =
            serde_json::from_str(&vector.payload_json).expect("identity");
        let fixture = Fixture::new();
        let request = signed(&vector.payload_json, &identity.message_id, &vector.name);
        assert_eq!(
            fixture.status(request).await,
            StatusCode::OK,
            "{}",
            vector.name
        );
        let (message, body) = fixture.admissions().remove(0);
        assert_eq!(
            body.as_ref(),
            vector.payload_json.as_bytes(),
            "{}",
            vector.name
        );
        assert_eq!(
            decode_message(&body).expect("decode"),
            message,
            "{}",
            vector.name
        );
    }
}

#[test]
fn builder_requires_token_and_normalizes_zero_options() {
    let builder = || {
        Handler::builder(
            Recorder {
                admitted: Admitted::default(),
                behavior: Behavior::Accept,
            },
            NonceStore {
                seen: Nonces::default(),
                calls: Arc::new(AtomicUsize::new(0)),
                behavior: NonceBehavior::Memory,
            },
        )
    };
    for token in ["", "   "] {
        let error = builder().token(token).build().expect_err("token required");
        assert!(
            error
                .to_string()
                .starts_with("iris: webhook token is required")
        );
    }
    let handler = builder()
        .token(" final-token ")
        .admit_timeout(Duration::ZERO)
        .nonce_timeout(Duration::ZERO)
        .max_body_bytes(0)
        .build()
        .expect("handler");
    assert_eq!(handler.admit_timeout, DEFAULT_ADMIT_TIMEOUT);
    assert_eq!(handler.nonce_timeout, DEFAULT_NONCE_TIMEOUT);
    assert_eq!(handler.max_body_bytes, DEFAULT_MAX_BODY_BYTES);
    assert!(!format!("{handler:?}").contains("final-token"));
}
