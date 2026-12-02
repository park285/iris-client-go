#[cfg(test)]
mod tests;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bytes::{Buf, Bytes};
use h3::error::{Code, StreamError};
use http::header::CONTENT_LENGTH;
use http::{HeaderValue, Uri};
use quinn::crypto::rustls::{HandshakeData, QuicClientConfig};
use rustls::RootCertStore;
use rustls_pki_types::CertificateDer;
use tokio::sync::Mutex;

use super::{Body, DialGuard, Driver, Incoming, Outgoing, spawn_driver, transport_failure};
use crate::endpoint::BaseEndpoint;
use crate::error::{Error, Sentinel};
use crate::pem;

const INITIAL_MTU: u16 = 1200;
const KEEP_ALIVE_PERIOD: Duration = Duration::from_secs(10);
const MAX_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const ALPN_H3: &[u8] = b"h3";
const DEFAULT_PORT: u16 = 443;

pub struct H3Settings<'a> {
    pub ca_file: &'a str,
    pub server_name: &'a str,
    pub guard: Option<Arc<dyn DialGuard>>,
}

pub struct H3Transport {
    config: quinn::ClientConfig,
    server_name: String,
    guard: Option<Arc<dyn DialGuard>>,
    cached: Mutex<Option<Arc<Connection>>>,
}

struct Connection {
    sender: h3::client::SendRequest<h3_quinn::OpenStreams, Bytes>,
    quic: quinn::Connection,
    _driver: Driver,
    _endpoint: quinn::Endpoint,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.quic.close(0_u32.into(), b"");
    }
}

pub struct Stream {
    inner: h3::client::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>,
    _connection: Arc<Connection>,
}

impl Stream {
    pub(crate) async fn next(&mut self) -> Result<Option<Bytes>, Error> {
        let chunk = self
            .inner
            .recv_data()
            .await
            .map_err(|error| transport_failure(&error))?;
        Ok(chunk.map(|mut data| data.copy_to_bytes(data.remaining())))
    }
}

fn trim_space(bytes: &[u8]) -> &[u8] {
    let space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let start = bytes
        .iter()
        .position(|byte| !space(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !space(byte))
        .map_or(start, |index| index + 1);
    &bytes[start..end]
}

pub fn parse_roots(pem_bytes: &[u8]) -> Result<RootCertStore, Error> {
    let mut roots = RootCertStore::empty();
    let mut remaining = pem_bytes;
    while !trim_space(remaining).is_empty() {
        let trimmed = trim_space(remaining);
        if !trimmed.starts_with(b"-----BEGIN ") {
            return Err(Error::message("iris: parse H3 CA cert file: non-PEM data"));
        }
        let decoded = pem::decode(trimmed)
            .ok_or_else(|| Error::message("iris: parse H3 CA cert file: malformed PEM block"))?;
        if decoded.block.kind != b"CERTIFICATE" || decoded.block.headers {
            return Err(Error::message(
                "iris: parse H3 CA cert file: unexpected PEM block",
            ));
        }
        roots
            .add(CertificateDer::from(decoded.block.bytes))
            .map_err(|error| {
                Error::message(format!(
                    "iris: parse H3 CA cert file: invalid certificate: {error}"
                ))
            })?;
        remaining = decoded.rest;
    }
    if roots.is_empty() {
        return Err(Error::message(
            "iris: parse H3 CA cert file: no PEM certificate",
        ));
    }
    Ok(roots)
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
    parse_roots(&pem_bytes)
}

fn client_config(roots: RootCertStore) -> Result<quinn::ClientConfig, Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut crypto = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| transport_failure(&error))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    crypto.alpn_protocols = vec![ALPN_H3.to_vec()];
    let quic = QuicClientConfig::try_from(crypto).map_err(|error| transport_failure(&error))?;
    let mut transport = quinn::TransportConfig::default();
    transport
        .initial_mtu(INITIAL_MTU)
        .keep_alive_interval(Some(KEEP_ALIVE_PERIOD))
        .max_idle_timeout(Some(
            quinn::IdleTimeout::try_from(MAX_IDLE_TIMEOUT)
                .map_err(|error| transport_failure(&error))?,
        ));
    let mut config = quinn::ClientConfig::new(Arc::new(quic));
    config.transport_config(Arc::new(transport));
    Ok(config)
}

pub fn select_address(addresses: &[SocketAddr], want_ipv6: bool) -> Option<SocketAddr> {
    addresses
        .iter()
        .find(|address| address.is_ipv6() == want_ipv6)
        .or_else(|| addresses.first())
        .copied()
}

pub async fn resolve(host: &str, port: u16, want_ipv6: bool) -> Result<SocketAddr, Error> {
    let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|error| Error::message(format!("lookup IP address: {error}")))?
        .collect();
    select_address(&addresses, want_ipv6)
        .ok_or_else(|| Error::message(format!("no addresses for {host}")))
}

async fn guarded_address(
    guard: &dyn DialGuard,
    authority: &str,
    host: &str,
    port: u16,
) -> Result<SocketAddr, Error> {
    let address = resolve(host, port, authority.starts_with('['))
        .await
        .map_err(|error| {
            Error::not_sent(
                &format!("resolve h3 dial addr {authority}: {error}"),
                vec![error],
            )
        })?;
    let denied = Error::sentinel(Sentinel::H3EgressDenied);
    if address.ip().is_unspecified() {
        let message =
            format!("{denied}: reject h3 dial addr {authority}: unusable destination address");
        return Err(Error::not_sent(&message, vec![denied]));
    }
    if let Err(error) = guard.check(address.ip()).await {
        let message = format!("{denied}: {error}");
        return Err(Error::not_sent(
            &message,
            vec![denied, Error::message(error.to_string())],
        ));
    }
    Ok(address)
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
    pub(crate) fn new(settings: H3Settings<'_>) -> Result<Self, Error> {
        let roots = load_roots(settings.ca_file)?;
        Ok(Self {
            config: client_config(roots)?,
            server_name: settings.server_name.to_owned(),
            guard: settings.guard,
            cached: Mutex::new(None),
        })
    }

    async fn address(&self, base: &BaseEndpoint) -> Result<SocketAddr, Error> {
        let port = port_of(base)?;
        let authority = join_host_port(base.hostname(), port);
        match &self.guard {
            Some(guard) => guarded_address(guard.as_ref(), &authority, base.hostname(), port).await,
            None => resolve(base.hostname(), port, authority.starts_with('[')).await,
        }
    }

    async fn dial(&self, base: &BaseEndpoint) -> Result<Connection, Error> {
        let address = self.address(base).await?;
        let server_name = if self.server_name.is_empty() {
            base.hostname()
        } else {
            &self.server_name
        };
        let bind = if address.is_ipv4() {
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))
        } else {
            SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))
        };
        let endpoint = quinn::Endpoint::client(bind).map_err(|error| transport_failure(&error))?;
        let connecting = endpoint
            .connect_with(self.config.clone(), address, server_name)
            .map_err(|error| transport_failure(&error))?;
        let quic = tokio::time::timeout(HANDSHAKE_TIMEOUT, connecting)
            .await
            .map_err(|_| Error::message("timeout: no recent network activity"))?
            .map_err(|error| transport_failure(&error))?;
        negotiated_h3(&quic)?;
        let (mut driver, sender) = h3::client::new(h3_quinn::Connection::new(quic.clone()))
            .await
            .map_err(|error| transport_failure(&error))?;
        let task = spawn_driver(async move {
            let _ = std::future::poll_fn(|context| driver.poll_close(context)).await;
        });
        Ok(Connection {
            sender,
            quic,
            _driver: task,
            _endpoint: endpoint,
        })
    }

    async fn connection(&self, base: &BaseEndpoint) -> Result<Arc<Connection>, Error> {
        let mut cached = self.cached.lock().await;
        if let Some(connection) = cached.as_ref()
            && connection.quic.close_reason().is_none()
        {
            return Ok(Arc::clone(connection));
        }
        *cached = None;
        let fresh = Arc::new(self.dial(base).await?);
        *cached = Some(Arc::clone(&fresh));
        Ok(fresh)
    }

    async fn forget(&self, stale: &Arc<Connection>) {
        let mut cached = self.cached.lock().await;
        if cached
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, stale))
        {
            *cached = None;
        }
    }

    pub(crate) async fn send(
        &self,
        base: &BaseEndpoint,
        request: &Outgoing,
    ) -> Result<Incoming, Error> {
        let connection = self.connection(base).await?;
        match exchange(Arc::clone(&connection), base, request).await {
            Ok(incoming) => Ok(incoming),
            Err(Failure::Failed(error)) => Err(error),
            Err(Failure::Unprocessed(_)) => {
                self.forget(&connection).await;
                let fresh = self.connection(base).await?;
                exchange(fresh, base, request)
                    .await
                    .map_err(Failure::into_error)
            }
        }
    }

    pub(crate) async fn close(&self) {
        self.cached.lock().await.take();
    }
}

enum Failure {
    Unprocessed(Error),
    Failed(Error),
}

impl Failure {
    fn of(error: &StreamError) -> Self {
        let unprocessed = match error {
            StreamError::RemoteClosing { .. } => true,
            StreamError::RemoteTerminate { code, .. } => *code == Code::H3_REQUEST_REJECTED,
            _ => false,
        };
        let error = transport_failure(error);
        if unprocessed {
            Self::Unprocessed(error)
        } else {
            Self::Failed(error)
        }
    }

    fn into_error(self) -> Error {
        match self {
            Self::Unprocessed(error) | Self::Failed(error) => error,
        }
    }
}

async fn exchange(
    connection: Arc<Connection>,
    base: &BaseEndpoint,
    request: &Outgoing,
) -> Result<Incoming, Failure> {
    let message = message(base, request).map_err(Failure::Failed)?;
    let mut sender = connection.sender.clone();
    let mut stream = sender
        .send_request(message)
        .await
        .map_err(|error| Failure::of(&error))?;
    for chunk in &request.body {
        stream
            .send_data(chunk.clone())
            .await
            .map_err(|error| Failure::of(&error))?;
    }
    stream.finish().await.map_err(|error| Failure::of(&error))?;
    let parts = loop {
        let response = stream
            .recv_response()
            .await
            .map_err(|error| Failure::of(&error))?;
        if !response.status().is_informational() {
            break response.into_parts().0;
        }
    };
    Ok(Incoming {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body: Body::H3(Box::new(Stream {
            inner: stream,
            _connection: connection,
        })),
    })
}

fn negotiated_h3(quic: &quinn::Connection) -> Result<(), Error> {
    let protocol = quic
        .handshake_data()
        .and_then(|data| data.downcast::<HandshakeData>().ok())
        .and_then(|data| data.protocol);
    if protocol.as_deref() == Some(ALPN_H3) {
        return Ok(());
    }
    Err(Error::message("iris: h3 ALPN was not negotiated"))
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
