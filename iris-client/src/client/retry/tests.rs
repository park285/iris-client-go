use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{
    MAX_REPLY_RETRY_AFTER_DELAY, MAX_RETRY_AFTER, half_jitter, parse_retry_after, retry_delay,
};
use crate::error::{Error, HttpError};

fn june_eighth() -> SystemTime {
    httpdate::parse_http_date("Mon, 08 Jun 2026 00:00:00 GMT").expect("fixed date")
}

fn rate_limited(retry_after: Duration) -> Error {
    Error::http(HttpError {
        status: 429,
        url: "/reply".to_owned(),
        retry_after: Some(retry_after),
        body: String::new(),
        code: None,
    })
    .context("wrapped")
}

#[test]
fn retry_after_reads_seconds_and_saturates_overflow() {
    assert_eq!(
        parse_retry_after("3", UNIX_EPOCH),
        Some(Duration::from_secs(3))
    );
    assert_eq!(
        parse_retry_after(" 3 ", UNIX_EPOCH),
        Some(Duration::from_secs(3))
    );
    for overflow in [
        "9223372036854775807",
        "9223372036854775808",
        "99999999999999999999999",
    ] {
        assert_eq!(
            parse_retry_after(overflow, UNIX_EPOCH),
            Some(MAX_RETRY_AFTER),
            "{overflow}"
        );
    }
}

#[test]
fn retry_after_reads_http_dates() {
    let now = june_eighth();
    let value = httpdate::fmt_http_date(now + Duration::from_secs(2));
    assert_eq!(parse_retry_after(&value, now), Some(Duration::from_secs(2)));
    assert_eq!(
        parse_retry_after("Fri, 31 Dec 9999 23:59:59 GMT", now),
        Some(MAX_RETRY_AFTER)
    );
}

#[test]
fn retry_after_ignores_invalid_and_past_values() {
    let now = june_eighth();
    for value in [
        "",
        "-1",
        "0",
        "garbage",
        "Sun, 07 Jun 2026 23:59:59 UTC",
        "Sun, 07 Jun 2026 23:59:59 GMT",
    ] {
        assert_eq!(parse_retry_after(value, now), None, "{value}");
    }
}

#[test]
fn half_jitter_spans_half_to_full_base() {
    let base = Duration::from_millis(200);
    assert_eq!(half_jitter(base, 0.0), base / 2);
    let high = half_jitter(base, 0.999_999);
    assert!(high > base / 2 && high <= base, "{high:?}");
    assert_eq!(half_jitter(base, 1.5), base);
    assert_eq!(half_jitter(base, -1.0), base / 2);
    assert_eq!(half_jitter(Duration::ZERO, 0.5), Duration::ZERO);
}

#[test]
fn plain_errors_use_bounded_varying_jitter() {
    let base = Duration::from_millis(200);
    let plain = Error::message("transport blip");
    let mut seen = HashSet::new();
    for _ in 0..1000 {
        let (delay, from_header) = retry_delay(&plain, base);
        assert!(!from_header);
        assert!(delay >= base / 2 && delay <= base, "{delay:?}");
        seen.insert(delay);
    }
    assert!(seen.len() >= 2, "{} distinct delays", seen.len());
}

#[test]
fn retry_after_takes_priority_and_is_clamped() {
    let base = Duration::from_millis(50);
    let cases = [
        (Duration::from_secs(2), Duration::from_secs(2)),
        (Duration::from_millis(1), base),
        (Duration::from_secs(10), MAX_REPLY_RETRY_AFTER_DELAY),
        (Duration::from_secs(30), MAX_REPLY_RETRY_AFTER_DELAY),
    ];
    for (retry_after, expected) in cases {
        for _ in 0..100 {
            assert_eq!(
                retry_delay(&rate_limited(retry_after), base),
                (expected, true),
                "{retry_after:?}"
            );
        }
    }
}

#[test]
fn in_bounds_retry_after_is_honored_verbatim() {
    let base = Duration::from_millis(200);
    for retry_after in [
        base,
        base + Duration::from_millis(100),
        Duration::from_secs(1),
        Duration::from_secs(5),
    ] {
        assert_eq!(
            retry_delay(&rate_limited(retry_after), base),
            (retry_after, true)
        );
    }
}
