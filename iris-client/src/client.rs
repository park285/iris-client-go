mod epoch;
mod exchange;
mod retry;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::Method;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use tokio::time::Instant;

use self::epoch::Epoch;
use self::exchange::Prepared;
use crate::endpoint::{self, BaseEndpoint};
use crate::error::{Error, Sentinel, TransportError};
use crate::hmac::{Signer, encode_query_component, hex, sha256_hex};
use crate::media;
use crate::multipart::{self, Envelope};
use crate::transport::{DialGuard, H3Settings, H3Transport, Http1Transport, Outgoing, Transport};
use crate::types::{
    MediaChunkRequest, MediaChunkResponse, MediaMetadata, MemberListResponse,
    NicknameHistorySearchResponse, PartSpec, QueryMemberStatsRequest, QueryRecentMessagesRequest,
    RecentMessagesResponse, ReplyAcceptedResponse, ReplyMention, ReplyRequest, ReplyStatusSnapshot,
    RoomEventRecord, RoomListResponse, StatsResponse,
};

pub const PATH_REPLY: &str = "/reply";
pub const PATH_REPLY_STATUS: &str = "/reply-status";
pub const PATH_READY: &str = "/ready";
pub const PATH_HEALTH: &str = "/health";
pub const PATH_ROOMS: &str = "/rooms";
pub const PATH_QUERY_MEMBER_STATS: &str = "/query/member-stats";
pub const PATH_QUERY_RECENT_MESSAGES: &str = "/query/recent-messages";
pub const PATH_AUTH_EPOCH: &str = "/auth/epoch";

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const PING_TIMEOUT: Duration = Duration::from_secs(5);
const CLIENT_REQUEST_ID_MIN: usize = 8;
const CLIENT_REQUEST_ID_MAX: usize = 160;
const PATH_SEGMENT_MAX: usize = 160;
const CONTENT_TYPE_JSON: &str = "application/json";
const MSG_TYPE_TEXT: &str = "text";
const MSG_TYPE_RICH_TEXT: &str = "richtext";
const MSG_TYPE_IMAGE: &str = "image";
const MSG_TYPE_IMAGE_MULTIPLE: &str = "image_multiple";
const MSG_TYPE_FILE: &str = "file";
const MIME_IMAGE_PNG: &str = "image/png";
const ALLOWED_MEDIA_TYPES: [&str; 5] = [
    MIME_IMAGE_PNG,
    "image/jpeg",
    "image/webp",
    "image/gif",
    "video/mp4",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TransportKind {
    #[default]
    H3,
    Http1,
}

impl TransportKind {
    pub fn parse(value: &str) -> Result<Self, Error> {
        match value.trim().to_lowercase().as_str() {
            "h3" => Ok(Self::H3),
            "http1" => Ok(Self::Http1),
            _ => Err(Error::message(format!(
                "iris: unsupported transport {value:?} (want h3 or http1)"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::H3 => "h3",
            Self::Http1 => "http1",
        }
    }
}

pub trait TransportMetrics: Send + Sync {
    fn observe_reply_retry(&self, attempt: u32, delay: Duration);
    fn observe_reply_retry_after(&self, delay: Duration);
}

struct NoopMetrics;

impl TransportMetrics for NoopMetrics {
    fn observe_reply_retry(&self, _attempt: u32, _delay: Duration) {}

    fn observe_reply_retry_after(&self, _delay: Duration) {}
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SendOptions {
    pub client_request_id: Option<String>,
    pub thread_id: Option<String>,
    pub image_content_type: Option<String>,
    pub mentions: Vec<ReplyMention>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ReplyFile {
    file_name: String,
    content_type: String,
    data: Bytes,
}

impl ReplyFile {
    pub fn new(
        file_name: impl Into<String>,
        content_type: impl Into<String>,
        data: impl Into<Bytes>,
    ) -> Self {
        Self {
            file_name: file_name.into(),
            content_type: content_type.into(),
            data: data.into(),
        }
    }

    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    pub const fn data(&self) -> &Bytes {
        &self.data
    }
}

impl fmt::Debug for ReplyFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplyFile")
            .field("file_name", &self.file_name)
            .field("content_type", &self.content_type)
            .field("byte_length", &self.data.len())
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomEventsQuery {
    pub chat_id: i64,
    pub user_id: Option<i64>,
    pub event_type: String,
    pub limit: i64,
    pub after: i64,
    pub before: i64,
    pub descending: bool,
}

pub struct ClientBuilder {
    base_url: String,
    bot_token: String,
    transport: TransportKind,
    timeout: Duration,
    reply_retry_max: u32,
    h3_server_name: String,
    h3_ca_cert_file: String,
    h3_dial_guard: Option<Arc<dyn DialGuard>>,
    metrics: Arc<dyn TransportMetrics>,
    unrestricted_http1: bool,
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("base_url", &crate::error::redacted_url(&self.base_url))
            .field("transport", &self.transport)
            .field("timeout", &self.timeout)
            .field("reply_retry_max", &self.reply_retry_max)
            .finish_non_exhaustive()
    }
}

impl Default for ClientBuilder {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            bot_token: String::new(),
            transport: TransportKind::H3,
            timeout: DEFAULT_TIMEOUT,
            reply_retry_max: 0,
            h3_server_name: String::new(),
            h3_ca_cert_file: String::new(),
            h3_dial_guard: None,
            metrics: Arc::new(NoopMetrics),
            unrestricted_http1: false,
        }
    }
}

impl ClientBuilder {
    #[must_use]
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    #[must_use]
    pub fn bot_token(mut self, bot_token: impl Into<String>) -> Self {
        self.bot_token = bot_token.into();
        self
    }

    #[must_use]
    pub const fn transport(mut self, transport: TransportKind) -> Self {
        self.transport = transport;
        self
    }

    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = if timeout.is_zero() {
            DEFAULT_TIMEOUT
        } else {
            timeout
        };
        self
    }

    #[must_use]
    pub const fn reply_retry(mut self, max_attempts: u32) -> Self {
        self.reply_retry_max = max_attempts;
        self
    }

    #[must_use]
    pub fn h3_server_name(mut self, server_name: &str) -> Self {
        server_name.trim().clone_into(&mut self.h3_server_name);
        self
    }

    #[must_use]
    pub fn h3_ca_cert_file(mut self, path: &str) -> Self {
        path.trim().clone_into(&mut self.h3_ca_cert_file);
        self
    }

    #[must_use]
    pub fn h3_dial_guard(mut self, guard: impl DialGuard + 'static) -> Self {
        self.h3_dial_guard = Some(Arc::new(guard));
        self
    }

    #[must_use]
    pub fn transport_metrics(mut self, metrics: impl TransportMetrics + 'static) -> Self {
        self.metrics = Arc::new(metrics);
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub const fn unrestricted_http1_for_tests(mut self) -> Self {
        self.transport = TransportKind::Http1;
        self.unrestricted_http1 = true;
        self
    }

    pub fn build(self) -> Result<Client, Error> {
        let base_url = self.base_url.trim();
        if base_url.is_empty() {
            return Err(Error::message("iris: base URL is required"));
        }
        let bot_token = self.bot_token.trim();
        if bot_token.is_empty() {
            return Err(Error::message("iris: bot token is required"));
        }
        let base = endpoint::parse(base_url)
            .map_err(|message| Error::message(format!("iris: invalid base endpoint: {message}")))?;
        let transport = self
            .select_transport(&base)
            .map_err(|error| error.context("select transport"))?;
        Ok(Client {
            inner: Arc::new(Inner {
                signer: Signer::new(bot_token),
                http1_probe_only: self.transport == TransportKind::Http1
                    && !self.unrestricted_http1,
                base,
                transport,
                timeout: self.timeout,
                reply_retry_max: self.reply_retry_max,
                metrics: self.metrics,
                epoch: Epoch::default(),
            }),
        })
    }

    fn select_transport(&self, base: &BaseEndpoint) -> Result<Transport, Error> {
        match self.transport {
            TransportKind::Http1 => {
                if !crate::transport::is_loopback_host(base.hostname()) {
                    return Err(Error::sentinel(Sentinel::Http1ProbeOnly));
                }
                if base.scheme() != "http" {
                    return Err(Error::message(
                        "iris: http1 transport requires an http base URL",
                    ));
                }
                Ok(Transport::Http1(Http1Transport))
            }
            TransportKind::H3 => {
                if base.scheme() != "https" {
                    return Err(Error::message(format!(
                        "iris: h3 transport requires https base URL, got {}",
                        base.scheme()
                    )));
                }
                let settings = H3Settings {
                    ca_file: &self.h3_ca_cert_file,
                    server_name: &self.h3_server_name,
                    guard: self.h3_dial_guard.clone(),
                };
                H3Transport::new(settings, base)
                    .map(|transport| Transport::H3(Box::new(transport)))
                    .map_err(|error| error.context("build h3 transport"))
            }
        }
    }
}

pub struct Inner {
    base: BaseEndpoint,
    signer: Signer,
    transport: Transport,
    timeout: Duration,
    reply_retry_max: u32,
    metrics: Arc<dyn TransportMetrics>,
    http1_probe_only: bool,
    epoch: Epoch,
}

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.inner.base.as_str())
            .field("transport", &self.inner.transport)
            .field("timeout", &self.inner.timeout)
            .finish_non_exhaustive()
    }
}

pub fn validate_client_request_id(id: &str) -> Result<(), Error> {
    let id = id.trim();
    let valid = (CLIENT_REQUEST_ID_MIN..=CLIENT_REQUEST_ID_MAX).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'));
    if valid {
        return Ok(());
    }
    Err(Error::message(
        "iris: clientRequestId must be 8..160 ASCII bytes using [A-Za-z0-9._:-]",
    ))
}

fn thread_id_value(thread_id: &str) -> Result<String, Error> {
    let trimmed = thread_id.trim();
    if trimmed.is_empty() {
        return Err(Error::message("iris: threadId must not be blank"));
    }
    if !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::message(format!(
            "iris: threadId must be numeric, got {thread_id:?}"
        )));
    }
    Ok(trimmed.to_owned())
}

fn validate_mention(mention: &ReplyMention) -> Result<(), Error> {
    mention.user_id.normalized().map_err(Error::message)?;
    if mention.len < 0 {
        return Err(Error::message(format!(
            "iris: mention len must be positive, got {}",
            mention.len
        )));
    }
    let has_nickname = !mention.nickname.trim().is_empty();
    let has_range = !mention.at.is_empty() && mention.len > 0;
    if !has_nickname && !has_range {
        return Err(Error::message("iris: mention requires nickname or at/len"));
    }
    if let Some(position) = mention.at.iter().find(|position| **position <= 0) {
        return Err(Error::message(format!(
            "iris: mention at positions must be positive, got {position}"
        )));
    }
    Ok(())
}

fn validate_send_options(options: &SendOptions) -> Result<(), Error> {
    if let Some(id) = &options.client_request_id {
        validate_client_request_id(id)?;
    }
    if let Some(thread_id) = &options.thread_id {
        thread_id_value(thread_id)?;
    }
    options.mentions.iter().try_for_each(validate_mention)
}

fn client_request_id(options: &SendOptions) -> Option<String> {
    options
        .client_request_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn thread_id(options: &SendOptions) -> Option<String> {
    options
        .thread_id
        .as_deref()
        .and_then(|value| thread_id_value(value).ok())
}

fn normalized_mentions(mentions: &[ReplyMention]) -> Result<Vec<ReplyMention>, Error> {
    mentions
        .iter()
        .map(|mention| {
            Ok(ReplyMention {
                user_id: mention.user_id.normalized().map_err(Error::message)?,
                ..mention.clone()
            })
        })
        .collect()
}

fn detect_image_content_type(data: &[u8]) -> Result<&'static str, Error> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Ok(MIME_IMAGE_PNG),
        [0xFF, 0xD8, 0xFF, ..] => Ok("image/jpeg"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Ok("image/webp"),
        [b'G', b'I', b'F', b'8', ..] => Ok("image/gif"),
        [_, _, _, _, b'f', b't', b'y', b'p', _, _, _, _, ..] => Ok("video/mp4"),
        _ => Err(Error::message("iris: unrecognized image format")),
    }
}

fn normalize_media_content_type(content_type: &str) -> Result<&'static str, Error> {
    let trimmed = content_type.trim();
    let essence = trimmed.split_once(';').map_or(trimmed, |(head, _)| head);
    let normalized = essence.trim().to_lowercase();
    ALLOWED_MEDIA_TYPES
        .into_iter()
        .find(|allowed| *allowed == normalized)
        .ok_or_else(|| {
            Error::message(format!(
                "iris: unsupported image content type {content_type:?}"
            ))
        })
}

fn image_content_types(
    images: &[Bytes],
    explicit: Option<&str>,
) -> Result<Vec<&'static str>, Error> {
    let detected = images
        .iter()
        .enumerate()
        .map(|(index, image)| {
            detect_image_content_type(image)
                .map_err(|error| error.context(&format!("image {index}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let Some(explicit) = explicit else {
        return Ok(detected);
    };
    let normalized = normalize_media_content_type(explicit)?;
    if images.len() != 1 {
        return Err(Error::message(
            "iris: imageContentType is supported only for SendImage",
        ));
    }
    if normalized != detected[0] {
        return Err(Error::message(format!(
            "iris: imageContentType {normalized:?} does not match detected image format {:?}",
            detected[0]
        )));
    }
    Ok(detected)
}

fn validate_image_options(options: &SendOptions) -> Result<(), Error> {
    if let Some(content_type) = &options.image_content_type {
        normalize_media_content_type(content_type)?;
    }
    if !options.mentions.is_empty() {
        return Err(Error::message(
            "iris: mentions are supported only for text and richtext replies",
        ));
    }
    Ok(())
}

fn validate_file_options(options: &SendOptions) -> Result<(), Error> {
    if options.image_content_type.is_some() {
        return Err(Error::message(
            "iris: imageContentType is supported only for SendImage",
        ));
    }
    if !options.mentions.is_empty() {
        return Err(Error::message(
            "iris: mentions are supported only for text and richtext replies",
        ));
    }
    Ok(())
}

fn safe_path_segment(label: &str, value: &str) -> Result<String, Error> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(Error::message(format!("iris: {label} must not be blank")));
    }
    if trimmed.len() > PATH_SEGMENT_MAX {
        return Err(Error::message(format!(
            "iris: {label} must be <= {PATH_SEGMENT_MAX} ASCII bytes"
        )));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(Error::message(format!(
            "iris: {label} must not be a dot segment"
        )));
    }
    if !trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
    {
        return Err(Error::message(format!(
            "iris: {label} must use only [A-Za-z0-9._:-]"
        )));
    }
    Ok(trimmed.to_owned())
}

pub fn canonical_query(path: &str, params: &[(&str, String)]) -> String {
    let mut pairs: Vec<String> = params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                encode_query_component(key),
                encode_query_component(value)
            )
        })
        .collect();
    if pairs.is_empty() {
        return path.to_owned();
    }
    pairs.sort();
    format!("{path}?{}", pairs.join("&"))
}

fn boundary() -> Result<String, Error> {
    let mut random = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| Error::message("iris: secure random source failed"))?;
    Ok(hex(&random))
}

fn json_prepared(path: &str, body: &impl Serialize) -> Result<Prepared, Error> {
    let payload = serde_json::to_vec(body)
        .map_err(|error| Error::message(format!("post {path}: encode request body: {error}")))?;
    Ok(Prepared {
        method: Method::POST,
        path: path.to_owned(),
        body_sha256: sha256_hex(&payload),
        body: vec![Bytes::from(payload)],
        content_type: Some(CONTENT_TYPE_JSON.to_owned()),
    })
}

fn envelope_prepared(envelope: Envelope) -> Prepared {
    Prepared {
        method: Method::POST,
        path: PATH_REPLY.to_owned(),
        body: envelope.chunks,
        body_sha256: envelope.body_sha256,
        content_type: Some(envelope.content_type),
    }
}

struct TextReply<'a> {
    kind: &'a str,
    room: &'a str,
    data: &'a str,
}

struct ImageReply<'a> {
    kind: &'a str,
    room: &'a str,
    images: &'a [Bytes],
    content_types: &'a [&'static str],
}

fn image_manifest<'a>(images: &[Bytes], content_types: &[&'a str]) -> Vec<PartSpec<'a>> {
    images
        .iter()
        .zip(content_types)
        .enumerate()
        .map(|(index, (image, content_type))| PartSpec {
            index,
            sha256_hex: sha256_hex(image),
            byte_length: image.len(),
            content_type,
            file_name: None,
        })
        .collect()
}

impl Client {
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    pub fn base_url(&self) -> &str {
        self.inner.base.as_str()
    }

    pub async fn close(&self) {
        self.inner.transport.close().await;
    }

    pub async fn send_message(
        &self,
        room: &str,
        message: &str,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        let reply = TextReply {
            kind: MSG_TYPE_TEXT,
            room,
            data: message,
        };
        self.send_text(&reply, options)
            .await
            .map_err(|error| error.context("send iris reply"))
    }

    pub async fn send_rich_text(
        &self,
        room: &str,
        markdown: &str,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        let reply = TextReply {
            kind: MSG_TYPE_RICH_TEXT,
            room,
            data: markdown,
        };
        self.send_text(&reply, options)
            .await
            .map_err(|error| error.context("send iris reply-richtext"))
    }

    async fn send_text(
        &self,
        reply: &TextReply<'_>,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        validate_send_options(options).map_err(|error| error.context("validate send options"))?;
        let client_request_id = client_request_id(options);
        let thread_id = thread_id(options);
        let request = ReplyRequest {
            client_request_id: client_request_id.as_deref(),
            kind: reply.kind,
            room: reply.room,
            data: reply.data,
            thread_id: thread_id.as_deref(),
            mentions: normalized_mentions(&options.mentions)?,
        };
        let prepared = json_prepared(PATH_REPLY, &request)?;
        self.inner
            .post_reply(&prepared, client_request_id.is_some())
            .await
    }

    pub async fn send_image(
        &self,
        room: &str,
        image: impl Into<Bytes>,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        validate_send_options(options).map_err(|error| error.context("validate send options"))?;
        validate_image_options(options).map_err(|error| error.context("validate send options"))?;
        let images = [image.into()];
        multipart::validate_images(&images)
            .map_err(|error| error.context("validate image payload"))?;
        let content_types = image_content_types(&images, options.image_content_type.as_deref())
            .map_err(|error| error.context("validate image content type"))?;
        let reply = ImageReply {
            kind: MSG_TYPE_IMAGE,
            room,
            images: &images,
            content_types: &content_types,
        };
        self.send_images(&reply, options)
            .await
            .map_err(|error| error.context("send iris image"))
    }

    pub async fn send_multiple_images(
        &self,
        room: &str,
        images: Vec<Bytes>,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        validate_send_options(options).map_err(|error| error.context("validate send options"))?;
        validate_image_options(options).map_err(|error| error.context("validate send options"))?;
        multipart::validate_images(&images)
            .map_err(|error| error.context("validate image payloads"))?;
        if options.image_content_type.is_some() {
            let error = Error::message("iris: imageContentType is supported only for SendImage");
            return Err(error.context("validate image content type"));
        }
        let content_types = image_content_types(&images, None)
            .map_err(|error| error.context("validate image content type"))?;
        let reply = ImageReply {
            kind: MSG_TYPE_IMAGE_MULTIPLE,
            room,
            images: &images,
            content_types: &content_types,
        };
        self.send_images(&reply, options)
            .await
            .map_err(|error| error.context("send iris multiple images"))
    }
}

impl Client {
    async fn send_images(
        &self,
        reply: &ImageReply<'_>,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        let client_request_id = client_request_id(options);
        let thread_id = thread_id(options);
        let metadata = MediaMetadata {
            client_request_id: client_request_id.as_deref(),
            kind: reply.kind,
            room: reply.room,
            thread_id: thread_id.as_deref(),
            images: Some(image_manifest(reply.images, reply.content_types)),
            files: None,
        };
        let metadata = serde_json::to_vec(&metadata).map_err(|error| {
            Error::message(format!("post {PATH_REPLY}: encode metadata: {error}"))
        })?;
        let envelope = multipart::image_envelope(
            &boundary()?,
            Bytes::from(metadata),
            reply.images,
            reply.content_types,
        )
        .map_err(|error| error.context("validate multipart envelope"))?;
        self.inner
            .post_reply(&envelope_prepared(envelope), client_request_id.is_some())
            .await
    }

    pub async fn send_file(
        &self,
        room: &str,
        file: &ReplyFile,
        options: &SendOptions,
    ) -> Result<ReplyAcceptedResponse, Error> {
        validate_send_options(options).map_err(|error| error.context("validate send options"))?;
        validate_file_options(options).map_err(|error| error.context("validate send options"))?;
        let content_type = multipart::normalize_reply_file(file)
            .map_err(|error| error.context("validate file payload"))?;
        let client_request_id = client_request_id(options);
        let thread_id = thread_id(options);
        let metadata = MediaMetadata {
            client_request_id: client_request_id.as_deref(),
            kind: MSG_TYPE_FILE,
            room,
            thread_id: thread_id.as_deref(),
            images: None,
            files: Some(vec![PartSpec {
                index: 0,
                sha256_hex: sha256_hex(file.data()),
                byte_length: file.data().len(),
                content_type: &content_type,
                file_name: Some(file.file_name()),
            }]),
        };
        let metadata = serde_json::to_vec(&metadata).map_err(|error| {
            Error::message(format!("post {PATH_REPLY}: encode metadata: {error}"))
        })?;
        let envelope = multipart::file_envelope(&boundary()?, &metadata, file, &content_type)
            .map_err(|error| {
                error.context(&format!("post {PATH_REPLY}: create multipart body factory"))
            })?;
        self.inner
            .post_reply(&envelope_prepared(envelope), client_request_id.is_some())
            .await
            .map_err(|error| error.context("send iris file"))
    }

    pub async fn get_reply_status(&self, request_id: &str) -> Result<ReplyStatusSnapshot, Error> {
        let segment = safe_path_segment("request ID", request_id)
            .map_err(|error| error.context("get reply status"))?;
        let path = format!("{PATH_REPLY_STATUS}/{segment}");
        let snapshot: ReplyStatusSnapshot = self.inner.get(&path).await?;
        if snapshot.request_id != request_id.trim() {
            return Err(Error::transport(TransportError {
                op: "get reply status".to_owned(),
                url: path,
                idempotent: true,
                cause: Some(Error::sentinel(Sentinel::ReplyStatusIdentityMismatch)),
            }));
        }
        Ok(snapshot)
    }

    pub async fn query_member_stats(
        &self,
        request: &QueryMemberStatsRequest,
    ) -> Result<StatsResponse, Error> {
        let prepared = json_prepared(PATH_QUERY_MEMBER_STATS, request)?;
        self.inner
            .post_reply(&prepared, true)
            .await
            .map_err(|error| error.context("query member stats"))
    }

    pub async fn query_recent_messages(
        &self,
        request: &QueryRecentMessagesRequest,
    ) -> Result<RecentMessagesResponse, Error> {
        let prepared = json_prepared(PATH_QUERY_RECENT_MESSAGES, request)?;
        self.inner
            .post_reply(&prepared, true)
            .await
            .map_err(|error| error.context("query recent messages"))
    }

    pub async fn get_rooms(&self) -> Result<RoomListResponse, Error> {
        self.inner.get(PATH_ROOMS).await
    }

    pub async fn get_members(&self, chat_id: i64) -> Result<MemberListResponse, Error> {
        self.inner
            .get(&format!("{PATH_ROOMS}/{chat_id}/members"))
            .await
    }

    pub async fn get_members_with_profile_refresh(
        &self,
        chat_id: i64,
        profile_user_id: i64,
    ) -> Result<MemberListResponse, Error> {
        let mut params = Vec::new();
        if profile_user_id > 0 {
            params.push(("profileUserId", profile_user_id.to_string()));
        }
        let path = canonical_query(&format!("{PATH_ROOMS}/{chat_id}/members"), &params);
        self.inner.get(&path).await
    }

    pub async fn get_room_events(
        &self,
        query: &RoomEventsQuery,
    ) -> Result<Vec<RoomEventRecord>, Error> {
        let mut params = Vec::new();
        let positive = [
            ("limit", query.limit),
            ("after", query.after),
            ("before", query.before),
        ];
        for (key, value) in positive {
            if value > 0 {
                params.push((key, value.to_string()));
            }
        }
        if !query.event_type.is_empty() {
            params.push(("eventType", query.event_type.clone()));
        }
        if let Some(user_id) = query.user_id {
            params.push(("userId", user_id.to_string()));
        }
        if query.descending {
            params.push(("order", "desc".to_owned()));
        }
        let path = canonical_query(&format!("{PATH_ROOMS}/{}/events", query.chat_id), &params);
        self.inner.get(&path).await
    }

    pub async fn search_nickname_history_exact(
        &self,
        chat_id: i64,
        name: &str,
        limit: i64,
    ) -> Result<NicknameHistorySearchResponse, Error> {
        let mut params = vec![
            ("match", "exact".to_owned()),
            ("name", name.trim().to_owned()),
        ];
        if limit > 0 {
            params.push(("limit", limit.to_string()));
        }
        let path = canonical_query(
            &format!("{PATH_ROOMS}/{chat_id}/nickname-history/search"),
            &params,
        );
        self.inner.get(&path).await
    }

    pub async fn fetch_media_chunk(
        &self,
        request: &MediaChunkRequest,
    ) -> Result<MediaChunkResponse, Error> {
        let normalized = media::normalize_request(request)
            .map_err(|error| error.context("validate media chunk request"))?;
        let prepared = json_prepared(media::PATH_MEDIA_CHUNK, &normalized)?;
        let response: MediaChunkResponse = self
            .inner
            .post_strict(&prepared)
            .await
            .map_err(|error| error.context("fetch iris media chunk"))?;
        media::validate_response(&response, &normalized)
            .map_err(|error| error.context("validate iris media chunk response"))?;
        Ok(response)
    }

    pub async fn ping(&self) -> Result<(), Error> {
        let inner = &self.inner;
        let deadline = Instant::now() + PING_TIMEOUT.min(inner.timeout);
        inner
            .check_probe_route(&Method::GET, PATH_READY)
            .map_err(|error| error.context("ping"))?;
        let request = Outgoing {
            method: Method::GET,
            target: PATH_READY.to_owned(),
            headers: http::HeaderMap::new(),
            body: Vec::new(),
        };
        let incoming = exchange::bounded(deadline, inner.transport.send(&inner.base, &request))
            .await
            .map_err(|cause| {
                Error::transport(TransportError {
                    op: "ping".to_owned(),
                    url: crate::error::redacted_url(&format!(
                        "{}{PATH_READY}",
                        inner.base.as_str()
                    )),
                    idempotent: true,
                    cause: Some(cause),
                })
            })?;
        if incoming.status != 200 {
            let failure = exchange::read_error_response(PATH_READY, incoming, deadline).await;
            return Err(Error::http(failure).context("ping"));
        }
        Ok(())
    }
}
