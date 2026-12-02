#[cfg(test)]
mod tests;

use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::header::CONTENT_LENGTH;
use http::{HeaderValue, Uri};
use iris_h3::{Client, ClientOptions, Kind, QuicSettings, RecvBody};
use rustls::RootCertStore;

use super::{Body, DialGuard, Incoming, Outgoing, transport_failure};
use crate::endpoint::BaseEndpoint;
use crate::error::{Error, Sentinel};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_PORT: u16 = 443;

pub struct H3Settings<'a> {
    pub ca_file: &'a str,
    pub server_name: &'a str,
    pub guard: Option<Arc<dyn DialGuard>>,
}

pub struct H3Transport {
    client: Client,
    authority: String,
    guarded: bool,
}

pub struct Stream(RecvBody);

impl Stream {
    pub(crate) async fn next(&mut self) -> Result<Option<Bytes>, Error> {
        self.0
            .next()
            .await
            .map_err(|error| transport_failure(&error))
    }
}

fn load_roots(ca_file: &str) -> Result<RootCertStore, Error> {
    if ca_file.is_empty() {
        return Err(Error::sentinel(Sentinel::MissingH3CaCertFile));
    }
    let pem_bytes = std::fs::read(Path::new(ca_file))
        .map_err(|error| Error::message(format!("read H3 CA cert file: {error}")))?;
    if pem_bytes.is_empty() {
        return Err(Error::sentinel(Sentinel::EmptyH3CaCertFile));
    }
    iris_h3::parse_roots(&pem_bytes).map_err(|error| Error::message(format!("iris: {error}")))
}

pub fn join_host_port(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn port_of(base: &BaseEndpoint) -> Result<u16, Error> {
    base.port().map_or(Ok(DEFAULT_PORT), |port| {
        port.parse()
            .map_err(|_| Error::message(format!("invalid port {port:?}")))
    })
}

impl H3Transport {
    pub(crate) fn new(settings: H3Settings<'_>, base: &BaseEndpoint) -> Result<Self, Error> {
        let roots = load_roots(settings.ca_file)?;
        let config = iris_h3::client_config(Arc::new(roots), QuicSettings::STACK)
            .map_err(|error| transport_failure(&error))?;
        let port = port_of(base)?;
        let options = ClientOptions {
            host: base.hostname().to_owned(),
            port,
            server_name: settings.server_name.to_owned(),
            guard: settings.guard,
            handshake_timeout: Some(HANDSHAKE_TIMEOUT),
        };
        Ok(Self {
            authority: join_host_port(base.hostname(), port),
            guarded: options.guard.is_some(),
            client: Client::new(config, options),
        })
    }

    fn failure(&self, error: &iris_h3::Error) -> Error {
        let authority = &self.authority;
        let denied = || Error::sentinel(Sentinel::H3EgressDenied);
        match error.kind() {
            Kind::Resolve if self.guarded => Error::not_sent(
                &format!("resolve h3 dial addr {authority}: {error}"),
                vec![Error::message(error.to_string())],
            ),
            Kind::Unusable => {
                let denied = denied();
                let message = format!("{denied}: reject h3 dial addr {authority}: {error}");
                Error::not_sent(&message, vec![denied])
            }
            Kind::Denied => {
                let denied = denied();
                let message = format!("{denied}: {error}");
                Error::not_sent(&message, vec![denied, Error::message(error.to_string())])
            }
            Kind::Protocol => Error::message(format!("iris: {error}")),
            _ => transport_failure(error),
        }
    }

    pub(crate) async fn send(
        &self,
        base: &BaseEndpoint,
        request: &Outgoing,
    ) -> Result<Incoming, Error> {
        let message = message(base, request)?;
        let response = self
            .client
            .send(&message, &request.body)
            .await
            .map_err(|error| self.failure(&error))?;
        Ok(Incoming {
            status: response.head.status.as_u16(),
            headers: response.head.headers,
            body: Body::H3(Box::new(Stream(response.body))),
        })
    }

    pub(crate) async fn close(&self) {
        self.client.close().await;
    }
}

fn message(base: &BaseEndpoint, request: &Outgoing) -> Result<http::Request<()>, Error> {
    let uri: Uri = format!("{}{}", base.as_str(), request.target)
        .parse()
        .map_err(|error| Error::message(format!("build iris request: {error}")))?;
    let mut message = http::Request::new(());
    *message.method_mut() = request.method.clone();
    *message.uri_mut() = uri;
    *message.headers_mut() = request.headers.clone();
    if !request.body.is_empty() {
        message
            .headers_mut()
            .insert(CONTENT_LENGTH, HeaderValue::from(request.body_length()));
    }
    Ok(message)
}

pub fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.to_canonical().is_loopback())
}
