#[cfg(test)]
mod tests;

use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, SystemTime};

use crate::error::{Error, Sentinel};

pub const MAX_REPLY_RETRY_AFTER_DELAY: Duration = Duration::from_secs(5);
pub const MAX_RETRY_AFTER: Duration = Duration::from_nanos(i64::MAX as u64);
pub const INITIAL_BACKOFF: Duration = Duration::from_millis(50);
pub const MAX_BACKOFF: Duration = Duration::from_secs(1);

pub fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let value = value.trim();
    let delay = if let Ok(seconds) = value.parse::<i64>() {
        Duration::from_secs(u64::try_from(seconds).ok()?)
    } else if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        MAX_RETRY_AFTER
    } else {
        httpdate::parse_http_date(value)
            .ok()?
            .duration_since(now)
            .ok()?
    };
    (!delay.is_zero()).then(|| delay.min(MAX_RETRY_AFTER))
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
    match error.http_error().and_then(|http| http.retry_after) {
        Some(retry_after) => (
            retry_after.max(fallback).min(MAX_REPLY_RETRY_AFTER_DELAY),
            true,
        ),
        None => (half_jitter(fallback, unit_random()), false),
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
