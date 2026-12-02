#[cfg(test)]
mod tests;

use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, SystemTime};

use crate::error::{Error, Sentinel};

pub const MAX_REPLY_RETRY_AFTER_DELAY: Duration = Duration::from_secs(5);
pub const MAX_RETRY_AFTER: Duration = Duration::from_nanos(i64::MAX as u64);
pub const INITIAL_BACKOFF: Duration = Duration::from_millis(50);
pub const MAX_BACKOFF: Duration = Duration::from_secs(1);

pub fn parse_retry_after(value: &str, now: SystemTime) -> Duration {
    let value = value.trim();
    if value.is_empty() {
        return Duration::ZERO;
    }
    if let Ok(seconds) = value.parse::<i64>() {
        return match u64::try_from(seconds) {
            Ok(0) | Err(_) => Duration::ZERO,
            Ok(seconds) if seconds > MAX_RETRY_AFTER.as_secs() => MAX_RETRY_AFTER,
            Ok(seconds) => Duration::from_secs(seconds),
        };
    }
    if value.bytes().all(|byte| byte.is_ascii_digit()) {
        return MAX_RETRY_AFTER;
    }
    httpdate::parse_http_date(value)
        .ok()
        .and_then(|when| when.duration_since(now).ok())
        .unwrap_or_default()
}

pub fn unit_random() -> f64 {
    let bits = RandomState::new().hash_one(()) >> 12;
    f64::from_bits(0x3ff0_0000_0000_0000 | bits) - 1.0
}

pub fn half_jitter(base: Duration, unit: f64) -> Duration {
    if base.is_zero() {
        return base;
    }
    let half = base / 2;
    half + base.saturating_sub(half).mul_f64(unit.clamp(0.0, 1.0))
}

pub fn retry_delay(error: &Error, fallback: Duration) -> (Duration, bool) {
    match error.http_error() {
        Some(http) if !http.retry_after.is_zero() => (
            http.retry_after
                .max(fallback)
                .min(MAX_REPLY_RETRY_AFTER_DELAY),
            true,
        ),
        _ => (half_jitter(fallback, unit_random()), false),
    }
}

fn retryable_transport(error: &Error) -> bool {
    (error.is(Sentinel::Transport) || error.is(Sentinel::NotSent))
        && !error.is(Sentinel::H3EgressDenied)
        && !error.is(Sentinel::ResponseTooLarge)
}

pub fn retryable_reply(error: &Error, has_key: bool) -> bool {
    !error.stops_retry()
        && !error.is(Sentinel::ResponseTooLarge)
        && (error.is(Sentinel::RateLimited) || (has_key && retryable_transport(error)))
}
