use super::{parse_http_error_code, truncate_error_body};

#[test]
fn error_code_accepts_bounded_token_values() {
    let longest = "A".repeat(128);
    let cases = [
        (
            r#"{"code":"CLIENT_REQUEST_ID_FAILED"}"#.to_owned(),
            "CLIENT_REQUEST_ID_FAILED",
        ),
        (
            r#"{"message":"m","code":" reply.state-1_x "}"#.to_owned(),
            "reply.state-1_x",
        ),
        (
            r#"{"code":"AUTH_EPOCH_MISMATCH"}"#.to_owned(),
            "AUTH_EPOCH_MISMATCH",
        ),
        (format!(r#"{{"code":"{longest}"}}"#), longest.as_str()),
    ];
    for (body, expected) in &cases {
        assert_eq!(parse_http_error_code(body.as_bytes()), *expected, "{body}");
    }
}

#[test]
fn error_code_rejects_low_trust_values() {
    let oversized = format!(r#"{{"code":"{}"}}"#, "A".repeat(129));
    let cases = [
        r#"{"code":"#,
        "CLIENT_REQUEST_ID_FAILED",
        r#"{"message":"failed"}"#,
        r#"{"code":42}"#,
        r#"{"code":"FAILED with details"}"#,
        oversized.as_str(),
        r#"{"code":"CLIENT_REQUEST_ID_FAILED""#,
        r#"{"code":" AUTH_EPOCH_MISMATCH"}"#,
        r#"{"code":"AUTH_EPOCH_MISMATCH\n"}"#,
    ];
    for body in cases {
        assert_eq!(parse_http_error_code(body.as_bytes()), "", "{body}");
    }
}

#[test]
fn error_body_is_capped_redacted_and_trimmed() {
    assert!(truncate_error_body("x".repeat(2000).as_bytes()).len() <= 512);
    let redacted = truncate_error_body(b"error context Bearer abcdef1234567890 trailing");
    assert!(!redacted.contains("abcdef1234567890"), "{redacted}");
    assert_eq!(truncate_error_body(b"  boom \n"), "boom");
}
