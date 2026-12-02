mod h3;
mod http1;

use std::fmt;
use std::future::Future;
use std::mem::DropGuard;
use std::net::IpAddr;
use std::pin::Pin;

use bytes::Bytes;
use http::{HeaderMap, Method};
use tokio::task::JoinHandle;

pub use self::h3::{H3Settings, H3Transport, is_loopback_host};
pub use self::http1::Http1Transport;
use crate::endpoint::BaseEndpoint;
use crate::error::Error;

pub type GuardError = Box<dyn std::error::Error + Send + Sync>;

pub type GuardFuture<'a> = Pin<Box<dyn Future<Output = Result<(), GuardError>> + Send + 'a>>;

pub trait DialGuard: Send + Sync {
    fn check(&self, address: IpAddr) -> GuardFuture<'_>;
}

pub struct Outgoing {
    pub method: Method,
    pub target: String,
    pub headers: HeaderMap,
    pub body: Vec<Bytes>,
}

impl Outgoing {
    pub(crate) fn body_length(&self) -> usize {
        self.body.iter().map(Bytes::len).sum()
    }
}

pub struct Incoming {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Body,
}

pub enum Body {
    H3(Box<h3::Stream>),
    Http1(http1::Stream),
}

impl Body {
    pub(crate) async fn next(&mut self) -> Result<Option<Bytes>, Error> {
        match self {
            Self::H3(stream) => stream.next().await,
            Self::Http1(stream) => stream.next().await,
        }
    }
}

pub enum Transport {
    H3(H3Transport),
    Http1(Http1Transport),
}

impl fmt::Debug for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::H3(_) => f.write_str("Transport::H3"),
            Self::Http1(_) => f.write_str("Transport::Http1"),
        }
    }
}

impl Transport {
    pub(crate) async fn send(
        &self,
        base: &BaseEndpoint,
        request: &Outgoing,
    ) -> Result<Incoming, Error> {
        match self {
            Self::H3(transport) => transport.send(base, request).await,
            Self::Http1(transport) => transport.send(base, request).await,
        }
    }

    pub(crate) async fn close(&self) {
        if let Self::H3(transport) = self {
            transport.close().await;
        }
    }
}

pub type Driver = DropGuard<JoinHandle<()>, fn(JoinHandle<()>)>;

pub fn spawn_driver(task: impl Future<Output = ()> + Send + 'static) -> Driver {
    DropGuard::new(tokio::spawn(task), |handle| handle.abort())
}

pub fn transport_failure(error: &impl fmt::Display) -> Error {
    Error::message(error.to_string())
}
