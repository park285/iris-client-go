use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use http::header::RETRY_AFTER;

use super::support::{ACCEPTED, Answer, Reply, Server, Turn, serve_protected};
use crate::client::{ReplyFile, SendOptions, TransportMetrics};
use crate::error::{
    Error, HTTP_ERROR_CODE_CLIENT_REQUEST_ID_ALREADY_EXISTS,
    HTTP_ERROR_CODE_CLIENT_REQUEST_ID_FAILED, HTTP_ERROR_CODE_CLIENT_REQUEST_ID_OUTCOME_UNKNOWN,
    HTTP_ERROR_CODE_CLIENT_REQUEST_ID_PAYLOAD_MISMATCH,
};
use crate::types::ReplyAcceptedResponse;

const CLIENT_REQUEST_ID: &str = "chatbotgo:log-42:reply-v1";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\npayload";

fn keyed() -> SendOptions {
    SendOptions {
        client_request_id: Some(CLIENT_REQUEST_ID.to_owned()),
        ..SendOptions::default()
    }
}

fn rate_limited() -> Reply {
    Reply::json(429, "{}").header(RETRY_AFTER, "0")
}

async fn send(
    server: &Server,
    retries: u32,
    options: &SendOptions,
) -> Result<ReplyAcceptedResponse, Error> {
    server
        .builder()
        .reply_retry(retries)
        .build()
        .expect("client")
        .send_message("room-a", "hello", options)
        .await
}

async fn first_attempt_aborts(answer: Answer) -> Server {
    serve_protected(move |turn: Turn| async move {
        if turn.attempt == 1 {
            Reply::Abort
        } else {
            answer()
        }
    })
    .await
}

fn accepted() -> Reply {
    Reply::json(200, ACCEPTED)
}

fn assert_unknown_outcome(error: &Error) {
    assert!(error.is_transport() && error.is_retryable(), "{error}");
    assert!(error.transport_error().is_some(), "{error}");
    assert!(error.http_error().is_none(), "{error}");
    assert_eq!(error.http_error_code(), None);
}

#[tokio::test]
async fn rate_limited_replies_retry_until_success() {
    let server = serve_protected(|turn: Turn| async move {
        if turn.attempt <= 2 {
            rate_limited()
        } else {
            accepted()
        }
    })
    .await;
    send(&server, 3, &SendOptions::default())
        .await
        .expect("accepted after retries");
    assert_eq!(server.attempts(), 3);
}

#[tokio::test]
async fn exhausted_rate_limit_keeps_the_status() {
    let server = serve_protected(|_| async { rate_limited() }).await;
    let error = send(&server, 3, &SendOptions::default())
        .await
        .expect_err("exhausted");
    assert!(error.is_rate_limited() && error.is_retryable(), "{error}");
    assert_eq!(error.http_error().map(|failure| failure.status), Some(429));
    assert_eq!(server.attempts(), 3);
}

#[tokio::test]
async fn server_errors_are_classified_but_only_rate_limits_retry() {
    let unavailable = serve_protected(|_| async { Reply::text(503, "down") }).await;
    let error = send(&unavailable, 3, &SendOptions::default())
        .await
        .expect_err("503");
    assert!(error.is_retryable(), "{error}");
    assert_eq!(unavailable.attempts(), 1);
    let internal = serve_protected(|_| async { Reply::text(500, "internal error") }).await;
    send(&internal, 3, &SendOptions::default())
        .await
        .expect_err("500");
    assert_eq!(internal.attempts(), 1);
}

#[tokio::test]
async fn non_success_statuses_are_errors() {
    for status in [300, 304] {
        let server = serve_protected(move |_| async move { Reply::text(status, "") }).await;
        assert!(send(&server, 1, &SendOptions::default()).await.is_err());
    }
}

#[tokio::test]
async fn transport_failure_retries_only_with_client_request_id() {
    let keyed_server = first_attempt_aborts(accepted).await;
    send(&keyed_server, 2, &keyed())
        .await
        .expect("retried with key");
    assert_eq!(keyed_server.attempts(), 2);
    let bare_server = first_attempt_aborts(accepted).await;
    let error = send(&bare_server, 2, &SendOptions::default())
        .await
        .expect_err("not retried");
    assert!(error.is_transport() && !error.is_retryable(), "{error}");
    assert_eq!(bare_server.attempts(), 1);
}

#[tokio::test]
async fn idempotent_reads_are_retryable_transport_failures() {
    let server = serve_protected(|_| async { Reply::Abort }).await;
    let error = server.client().get_rooms().await.expect_err("aborted");
    assert!(error.is_transport() && error.is_retryable(), "{error}");
    let keyed_error = send(&server, 1, &keyed()).await.expect_err("aborted");
    assert!(
        keyed_error.is_transport() && keyed_error.is_retryable(),
        "{keyed_error}"
    );
}

#[tokio::test]
async fn error_responses_carry_operation_context() {
    let server = serve_protected(|_| async { Reply::text(500, "boom") }).await;
    let client = server.client();
    let options = SendOptions::default();
    let images = vec![Bytes::from_static(PNG), Bytes::from_static(PNG)];
    let cases = [
        (
            client.send_message("room-a", "hello", &options).await.err(),
            "send iris reply: post /reply: iris /reply returned 500: boom",
        ),
        (
            client
                .send_image("room-a", Bytes::from_static(PNG), &options)
                .await
                .err(),
            "send iris image: post /reply: iris /reply returned 500: boom",
        ),
        (
            client
                .send_multiple_images("room-a", images, &options)
                .await
                .err(),
            "send iris multiple images: post /reply: iris /reply returned 500: boom",
        ),
        (
            client.get_rooms().await.err(),
            "iris /rooms returned 500: boom",
        ),
    ];
    for (error, expected) in cases {
        let message = error.map_or_default(|error| error.to_string());
        assert!(message.contains(expected), "{message}");
    }
}

#[tokio::test]
async fn unknown_outcome_survives_later_rate_limits() {
    let server =
        first_attempt_aborts(|| Reply::text(429, "slow down").header(RETRY_AFTER, "0")).await;
    let error = send(&server, 3, &keyed()).await.expect_err("unknown");
    assert_unknown_outcome(&error);
    assert!(!error.is_rate_limited(), "{error}");
    assert!(error.to_string().contains("429"), "{error}");
    assert_eq!(server.attempts(), 3);
}

static ANSWERS_WITHOUT_ADMISSION: [Answer; 5] = [
    || Reply::json(503, r#"{"message":"reply admission store unavailable"}"#),
    || Reply::json(401, r#"{"message":"unauthorized"}"#),
    || Reply::json(400, r#"{"message":"invalid reply request"}"#),
    || Reply::json(409, r#"{"message":"conflict"}"#),
    || Reply::json(409, r#"{"message":"conflict","code":"SOMETHING_ELSE"}"#),
];

#[tokio::test]
async fn unknown_outcome_survives_a_final_answer_without_admission_code() {
    for answer in ANSWERS_WITHOUT_ADMISSION {
        let server = first_attempt_aborts(answer).await;
        let error = send(&server, 2, &keyed()).await.expect_err("unknown");
        assert_unknown_outcome(&error);
        assert!(!error.is_permanent() && !error.is_auth_failed(), "{error}");
        assert_eq!(server.attempts(), 2);
    }
}

static ADMISSION_ANSWERS: [(Answer, &str); 4] = [
    (
        || {
            Reply::json(
                409,
                r#"{"message":"conflict","code":"CLIENT_REQUEST_ID_FAILED"}"#,
            )
        },
        HTTP_ERROR_CODE_CLIENT_REQUEST_ID_FAILED,
    ),
    (
        || {
            Reply::json(
                409,
                r#"{"message":"conflict","code":"CLIENT_REQUEST_ID_OUTCOME_UNKNOWN"}"#,
            )
        },
        HTTP_ERROR_CODE_CLIENT_REQUEST_ID_OUTCOME_UNKNOWN,
    ),
    (
        || {
            Reply::json(
                409,
                r#"{"message":"conflict","code":"CLIENT_REQUEST_ID_PAYLOAD_MISMATCH"}"#,
            )
        },
        HTTP_ERROR_CODE_CLIENT_REQUEST_ID_PAYLOAD_MISMATCH,
    ),
    (
        || {
            Reply::json(
                409,
                r#"{"message":"conflict","code":"CLIENT_REQUEST_ID_ALREADY_EXISTS"}"#,
            )
        },
        HTTP_ERROR_CODE_CLIENT_REQUEST_ID_ALREADY_EXISTS,
    ),
];

#[tokio::test]
async fn admission_answer_replaces_unknown_outcome() {
    for (answer, code) in ADMISSION_ANSWERS {
        let server = first_attempt_aborts(answer).await;
        let error = send(&server, 2, &keyed()).await.expect_err("conflict");
        assert_eq!(error.http_error_code(), Some(code));
        assert!(!error.is_transport(), "{error}");
        assert_eq!(error.http_error().map(|failure| failure.status), Some(409));
    }
}

#[tokio::test]
async fn multipart_retries_resend_identical_bytes() {
    let server = serve_protected(|turn: Turn| async move {
        if turn.attempt % 2 == 1 {
            rate_limited()
        } else {
            accepted()
        }
    })
    .await;
    let client = server.builder().reply_retry(3).build().expect("client");
    client
        .send_image("room-a", Bytes::from_static(PNG), &keyed())
        .await
        .expect("image accepted");
    let file = ReplyFile::new(
        "payload.bin",
        "application/octet-stream",
        Bytes::from_static(b"payload"),
    );
    client
        .send_file("room-a", &file, &keyed())
        .await
        .expect("file accepted");
    let bodies: Vec<Bytes> = server
        .protected()
        .into_iter()
        .map(|request| request.body)
        .collect();
    assert_eq!(bodies.len(), 4);
    assert!(!bodies[0].is_empty() && !bodies[2].is_empty());
    assert_eq!(bodies[0], bodies[1]);
    assert_eq!(bodies[2], bodies[3]);
}

#[tokio::test]
async fn file_transport_retry_requires_client_request_id() {
    let file = ReplyFile::new(
        "payload.bin",
        "application/octet-stream",
        Bytes::from_static(b"payload"),
    );
    let bare = first_attempt_aborts(accepted).await;
    let client = bare.builder().reply_retry(2).build().expect("client");
    assert!(
        client
            .send_file("room-a", &file, &SendOptions::default())
            .await
            .is_err()
    );
    assert_eq!(bare.attempts(), 1);
    let keyed_server = first_attempt_aborts(accepted).await;
    let client = keyed_server
        .builder()
        .reply_retry(2)
        .build()
        .expect("client");
    client
        .send_file("room-a", &file, &keyed())
        .await
        .expect("retried");
    let bodies: Vec<Bytes> = keyed_server
        .protected()
        .into_iter()
        .map(|request| request.body)
        .collect();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0], bodies[1]);
}

type Event = (&'static str, u32, Duration);

#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<Event>>>);

impl Events {
    fn push(&self, event: Event) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }

    fn snapshot(&self) -> Vec<Event> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl TransportMetrics for Events {
    fn observe_reply_retry(&self, attempt: u32, delay: Duration) {
        self.push(("reply_retry", attempt, delay));
    }

    fn observe_reply_retry_after(&self, delay: Duration) {
        self.push(("reply_retry_after", 0, delay));
    }
}

async fn observed_events(answer: Answer) -> Vec<Event> {
    let server = serve_protected(move |_| async move { answer() }).await;
    let events = Events::default();
    let client = server
        .builder()
        .reply_retry(2)
        .transport_metrics(events.clone())
        .build()
        .expect("client");
    assert!(
        client
            .send_message("room-a", "hello", &SendOptions::default())
            .await
            .is_err()
    );
    events.snapshot()
}

#[tokio::test]
async fn metrics_observe_retry_after_delay() {
    let events = observed_events(|| Reply::json(429, "{}").header(RETRY_AFTER, "1")).await;
    assert_eq!(
        events,
        [
            ("reply_retry", 1, Duration::from_secs(1)),
            ("reply_retry_after", 0, Duration::from_secs(1)),
        ]
    );
}

#[tokio::test]
async fn metrics_skip_retry_after_without_header() {
    let events = observed_events(|| Reply::json(429, "{}")).await;
    assert_eq!(events.len(), 1);
    let (name, attempt, delay) = events[0];
    assert_eq!((name, attempt), ("reply_retry", 1));
    assert!(
        delay >= Duration::from_millis(25) && delay <= Duration::from_millis(50),
        "{delay:?}"
    );
}
