use std::sync::Mutex;

use bytes::Bytes;
use http::{HeaderMap, Method};
use serde::Deserialize;
use tokio::time::Instant;

use super::exchange::{append_capped, bounded, retry_after_of};
use super::{Inner, PATH_AUTH_EPOCH};
use crate::error::{AUTH_EPOCH_MISMATCH_CODE, Error, HttpError, Sentinel, TransportError};
use crate::json;
use crate::transport::{Body, Outgoing};

const RESPONSE_MAX_BYTES: usize = 1024;

#[derive(Default)]
pub struct Epoch {
    value: Mutex<String>,
    loading: tokio::sync::Mutex<()>,
}

#[derive(Deserialize)]
struct EpochDocument {
    #[serde(default, deserialize_with = "json::nullable")]
    epoch: String,
}

pub fn valid_epoch(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn transport_error(op: &str, cause: Error) -> Error {
    if cause.is(Sentinel::Http1ProbeOnly) {
        return cause;
    }
    let cause = if cause.is(Sentinel::NotSent) {
        cause
    } else {
        Error::not_sent(&cause.to_string(), vec![cause])
    };
    Error::transport(TransportError {
        op: op.to_owned(),
        url: PATH_AUTH_EPOCH.to_owned(),
        idempotent: false,
        cause: Some(cause),
    })
}

impl Epoch {
    fn current(&self) -> Option<String> {
        let value = self
            .value
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (!value.is_empty()).then(|| value.clone())
    }

    fn store(&self, epoch: &str) {
        let mut value = self
            .value
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        epoch.clone_into(&mut value);
    }

    fn forget(&self, used: &str) {
        let mut value = self
            .value
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *value == used {
            value.clear();
        }
    }
}

impl Inner {
    pub(crate) async fn auth_epoch(&self, deadline: Instant) -> Result<String, Error> {
        if Instant::now() >= deadline {
            let error = Error::sentinel(Sentinel::DeadlineExceeded);
            return Err(transport_error("discover authentication epoch", error));
        }
        if let Some(value) = self.epoch.current() {
            return Ok(value);
        }
        let _loading = bounded(deadline, async { Ok(self.epoch.loading.lock().await) })
            .await
            .map_err(|error| transport_error("wait for authentication epoch", error))?;
        if let Some(value) = self.epoch.current() {
            return Ok(value);
        }
        match self.fetch_auth_epoch(deadline).await {
            Ok(value) => {
                self.epoch.store(&value);
                Ok(value)
            }
            Err(error) if error.is(Sentinel::NotSent) => Err(error),
            Err(error) => {
                let message = format!("discover authentication epoch: {error}");
                Err(Error::not_sent(&message, vec![error]))
            }
        }
    }

    async fn fetch_auth_epoch(&self, deadline: Instant) -> Result<String, Error> {
        let request = Outgoing {
            method: Method::GET,
            target: PATH_AUTH_EPOCH.to_owned(),
            headers: HeaderMap::new(),
            body: Vec::new(),
        };
        self.check_probe_route(&Method::GET, PATH_AUTH_EPOCH)?;
        let mut incoming = bounded(deadline, self.transport.send(&self.base, &request))
            .await
            .map_err(|error| transport_error("discover authentication epoch", error))?;
        if let Some(refusal) = super::exchange::redirect_refusal(&self.base, &incoming) {
            return Err(transport_error("discover authentication epoch", refusal));
        }
        if incoming.status != 200 {
            return Err(Error::http(HttpError {
                status: incoming.status,
                url: PATH_AUTH_EPOCH.to_owned(),
                retry_after: retry_after_of(&incoming.headers),
                body: String::new(),
                code: String::new(),
            }));
        }
        let payload = read_limited(&mut incoming.body, deadline)
            .await
            .map_err(|error| transport_error("read authentication epoch", error))?;
        parse_epoch(&payload)
    }

    pub(crate) fn should_refresh(
        &self,
        nonce: &str,
        error: &HttpError,
        refreshed: &mut bool,
    ) -> bool {
        if error.status != 401 || error.code() != AUTH_EPOCH_MISMATCH_CODE {
            return false;
        }
        let Some((used, _)) = nonce.split_once('.') else {
            return false;
        };
        if !valid_epoch(used) {
            return false;
        }
        self.epoch.forget(used);
        !std::mem::replace(refreshed, true)
    }
}

async fn read_limited(body: &mut Body, deadline: Instant) -> Result<Bytes, Error> {
    let mut payload = Vec::new();
    while payload.len() <= RESPONSE_MAX_BYTES {
        match bounded(deadline, body.next()).await? {
            Some(chunk) => append_capped(&mut payload, &chunk, RESPONSE_MAX_BYTES),
            None => break,
        }
    }
    Ok(Bytes::from(payload))
}

fn parse_epoch(payload: &[u8]) -> Result<String, Error> {
    if payload.len() > RESPONSE_MAX_BYTES {
        return Err(Error::sentinel(Sentinel::ResponseTooLarge));
    }
    let document: EpochDocument =
        json::decode(payload).map_err(|_| Error::message("invalid authentication epoch JSON"))?;
    if !valid_epoch(&document.epoch) {
        return Err(Error::message("invalid authentication epoch format"));
    }
    Ok(document.epoch)
}
