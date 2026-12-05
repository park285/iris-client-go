use super::{
    Error, HTTP_ERROR_CODE_CLIENT_REQUEST_ID_ALREADY_EXISTS,
    HTTP_ERROR_CODE_CLIENT_REQUEST_ID_FAILED, HTTP_ERROR_CODE_CLIENT_REQUEST_ID_OUTCOME_UNKNOWN,
    HTTP_ERROR_CODE_CLIENT_REQUEST_ID_PAYLOAD_MISMATCH, HttpError, Sentinel, TransportError,
};

fn http(status: u16, code: Option<&str>) -> Error {
    Error::http(HttpError {
        status,
        url: "/reply".to_owned(),
        retry_after: None,
        body: String::new(),
        code: code.map(str::to_owned),
    })
}

fn transport(idempotent: bool, cause: Option<Error>) -> Error {
    Error::transport(TransportError {
        op: "post".to_owned(),
        url: "/reply".to_owned(),
        idempotent,
        cause,
    })
}

#[test]
fn http_status_classification_matches_go_sentinels() {
    let retryable = http(503, None).context("send");
    assert!(retryable.is_retryable() && !retryable.is_permanent());
    assert_eq!(retryable.http_error().map(|error| error.status), Some(503));
    let permanent = http(400, None);
    assert!(permanent.is_permanent() && !permanent.is_retryable());
    assert!(http(401, None).is_auth_failed());
    assert!(http(403, None).is_auth_failed());
    let limited = http(429, None);
    assert!(limited.is_rate_limited() && limited.is_retryable() && !limited.is_permanent());
}

#[test]
fn epoch_mismatch_is_retryable_and_not_sent() {
    let mismatch = http(401, Some("AUTH_EPOCH_MISMATCH"));
    assert!(mismatch.is_retryable() && mismatch.is_not_sent());
    assert!(!mismatch.is_auth_failed() && !mismatch.is_permanent());
}

#[test]
fn transport_classification_follows_idempotency_and_causes() {
    let cases = [
        (transport(false, None), true, false, false),
        (transport(true, None), true, false, true),
        (
            transport(false, Some(Error::sentinel(Sentinel::NotSent))),
            false,
            true,
            true,
        ),
        (
            transport(
                true,
                Some(Error::wrap(
                    "denied",
                    vec![
                        Error::sentinel(Sentinel::NotSent),
                        Error::sentinel(Sentinel::H3EgressDenied),
                    ],
                )),
            ),
            false,
            true,
            false,
        ),
        (
            transport(true, Some(Error::sentinel(Sentinel::ResponseTooLarge))),
            true,
            false,
            false,
        ),
    ];
    for (error, is_transport, is_not_sent, is_retryable) in cases {
        assert_eq!(error.is_transport(), is_transport, "{error}");
        assert_eq!(error.is_not_sent(), is_not_sent, "{error}");
        assert_eq!(error.is_retryable(), is_retryable, "{error}");
    }
}

#[test]
fn identity_mismatch_is_permanent_and_not_retryable() {
    let error = transport(
        true,
        Some(Error::sentinel(Sentinel::ReplyStatusIdentityMismatch)),
    );
    assert!(error.is_permanent() && !error.is_retryable() && error.is_transport());
}

#[test]
fn transport_error_display_redacts_url_secrets() {
    let error = Error::transport(TransportError {
        op: "post".to_owned(),
        url: "https://user:secret@iris.test/reply?token=abc123&room=42#frag".to_owned(),
        idempotent: false,
        cause: None,
    });
    let text = error.to_string();
    for leaked in ["user", "secret", "abc123", "token", "room=42", "frag"] {
        assert!(!text.contains(leaked), "{text}");
    }
    assert!(text.contains("https://iris.test/reply"), "{text}");
}

#[test]
fn http_error_display_redacts_body_tokens() {
    let mut error = HttpError {
        status: 500,
        url: "/reply".to_owned(),
        retry_after: None,
        body: "error context Bearer abcdef1234567890 trailing".to_owned(),
        code: None,
    };
    assert!(!error.to_string().contains("abcdef1234567890"));
    error.body = "X-Iris-Secret: abcdef1234567890".to_owned();
    assert!(!error.to_string().contains("abcdef1234567890"));
    assert!(!format!("{error:?}").contains("abcdef1234567890"));
}

#[test]
fn http_error_display_and_debug_omit_the_query() {
    let error = HttpError {
        status: 500,
        url: "/rooms/1/nickname-history/search?match=exact&name=secret-nickname".to_owned(),
        retry_after: None,
        body: "boom".to_owned(),
        code: None,
    };
    let wrapped = Error::http(error.clone()).context("get /rooms/1/nickname-history/search");
    for text in [error.to_string(), format!("{error:?}"), wrapped.to_string()] {
        assert!(!text.contains("secret-nickname"), "{text}");
        assert!(text.contains("/rooms/1/nickname-history/search"), "{text}");
    }
    assert_eq!(
        error.to_string(),
        "iris /rooms/1/nickname-history/search returned 500: boom"
    );
}

#[test]
fn client_request_id_conflict_predicates() {
    let cases = [
        (
            http(409, Some(HTTP_ERROR_CODE_CLIENT_REQUEST_ID_FAILED)).context("publish reply"),
            true,
            true,
        ),
        (
            http(
                409,
                Some(HTTP_ERROR_CODE_CLIENT_REQUEST_ID_PAYLOAD_MISMATCH),
            ),
            false,
            true,
        ),
        (
            http(409, Some(HTTP_ERROR_CODE_CLIENT_REQUEST_ID_OUTCOME_UNKNOWN)),
            false,
            true,
        ),
        (
            http(409, Some(HTTP_ERROR_CODE_CLIENT_REQUEST_ID_ALREADY_EXISTS)),
            false,
            true,
        ),
        (http(409, None), false, false),
        (http(409, Some("SOMETHING_ELSE")), false, false),
        (
            http(400, Some(HTTP_ERROR_CODE_CLIENT_REQUEST_ID_FAILED)),
            false,
            false,
        ),
        (
            http(500, Some(HTTP_ERROR_CODE_CLIENT_REQUEST_ID_FAILED)),
            false,
            false,
        ),
        (Error::message("network unavailable"), false, false),
    ];
    for (error, pre_handoff, unrecoverable) in cases {
        assert_eq!(
            error.is_pre_handoff_client_request_id_conflict(),
            pre_handoff,
            "{error}"
        );
        assert_eq!(
            error.is_unrecoverable_client_request_id_conflict(),
            unrecoverable,
            "{error}"
        );
    }
}

#[test]
fn stop_marks_retry_boundary_without_changing_classification() {
    let error = http(429, None).stop().context("post /reply");
    assert!(error.stops_retry() && error.is_rate_limited());
    assert!(!http(429, None).stops_retry());
}

#[test]
fn source_skips_the_retry_boundary_marker() {
    let error = http(429, None)
        .context("fetch")
        .stop()
        .context("post /reply");
    let chain: Vec<String> =
        std::iter::successors(Some(&error as &dyn std::error::Error), |error| {
            error.source()
        })
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        chain,
        [
            "post /reply: fetch: iris /reply returned 429",
            "fetch: iris /reply returned 429",
            "iris /reply returned 429",
        ]
    );
}

#[test]
fn source_skips_classification_markers_to_reach_the_cause() {
    let cause = http(503, None).context("fetch epoch");
    let error = Error::not_sent("fetch epoch", vec![cause]).context("send reply");
    let chain: Vec<String> =
        std::iter::successors(Some(&error as &dyn std::error::Error), |error| {
            error.source()
        })
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        chain,
        [
            "send reply: iris: request not sent: fetch epoch",
            "iris: request not sent: fetch epoch",
            "fetch epoch: iris /reply returned 503",
            "iris /reply returned 503",
        ]
    );
    let marked = Error::not_sent("denied", vec![Error::sentinel(Sentinel::H3EgressDenied)]);
    assert_eq!(
        std::error::Error::source(&marked).map(ToString::to_string),
        Some(Sentinel::NotSent.text().to_owned())
    );
}

#[test]
fn foreign_causes_stay_reachable_through_transport_errors() {
    let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
    let cause = Error::caused("dial tcp 127.0.0.1:1: connection refused", refused);
    let error = transport(true, Some(cause)).context("get /rooms");
    let found = std::iter::successors(Some(&error as &dyn std::error::Error), |error| {
        error.source()
    })
    .find_map(|error| error.downcast_ref::<std::io::Error>())
    .map(std::io::Error::kind);
    assert_eq!(found, Some(std::io::ErrorKind::ConnectionRefused));
    let typed = error.transport_error().expect("transport error");
    let through_struct = std::error::Error::source(typed).map(ToString::to_string);
    assert_eq!(
        through_struct.as_deref(),
        Some("dial tcp 127.0.0.1:1: connection refused")
    );
    assert!(error.is_retryable() && error.is_transport());
}
