//! One HTTP hop: what [`super::VtopClient::send_request`] hands to the
//! network. A transport never follows redirects and keeps no cookies; the
//! client adds its `Cookie` header and reads every `Set-Cookie` itself (into
//! its [`crate::session::CookieStore`]). The
//! server uses reqwest (feature `reqwest`); the app passes OkHttp through
//! `vmate-core`.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use vtop_proto::http::Response as ProtoResponse;

/// A request with its final headers (the defaults and `Cookie` included).
/// `Debug` shows only the method and the URL without its query: headers
/// carry cookies, the body a password or OTP, a download's query the CSRF
/// token.
pub struct Hop {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The whole hop, body included.
    pub timeout: Duration,
    pub connect_timeout: Duration,
    /// A download: the transport may write the body to this file instead
    /// of returning it ([`HopResponse::saved`]); one that can't returns it
    /// as usual.
    pub download_to: Option<std::path::PathBuf>,
    /// Whether it may be sent again after a failed attempt, over another route too
    /// ([`vtop_proto::http::Request::retry`]).
    pub retry: bool,
}

impl fmt::Debug for Hop {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let url = self.url.split('?').next().unwrap_or_default();
        write!(formatter, "Hop({} {url})", self.method)
    }
}

/// A hop that got no answer. The text never carries the URL's query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Timeout(String),
    /// No connection: DNS, refused, unreachable.
    Connect(String),
    Other(String),
}

impl TransportError {
    pub fn is_timeout(&self) -> bool {
        matches!(self, Self::Timeout(_))
    }

    pub fn is_connect(&self) -> bool {
        matches!(self, Self::Connect(_))
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout(reason) | Self::Connect(reason) | Self::Other(reason) => {
                formatter.write_str(reason)
            }
        }
    }
}

impl std::error::Error for TransportError {}

/// A hop's answer as it came (a 3xx too). `url` is the URL that answered.
/// The body is in memory, or (reqwest) still on the wire, so a download
/// can stream and a head-only call can drop it unread. `Debug` shows the
/// status and the URL without its query.
pub struct HopResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub url: String,
    body: Body,
}

enum Body {
    Whole(Vec<u8>),
    /// Written to the hop's `download_to`; its size.
    Saved(u64),
    #[cfg(feature = "reqwest")]
    Stream(reqwest::Response, tracing::Span),
}

impl fmt::Debug for HopResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let url = self.url.split('?').next().unwrap_or_default();
        write!(formatter, "HopResponse({} {url})", self.status)
    }
}

impl HopResponse {
    /// The answer of a transport that read the whole body.
    pub fn whole(status: u16, headers: Vec<(String, String)>, url: String, body: Vec<u8>) -> Self {
        Self {
            status,
            headers,
            url,
            body: Body::Whole(body),
        }
    }

    /// The answer of a transport that wrote the body, `size` bytes, to the
    /// hop's `download_to`.
    pub fn saved(status: u16, headers: Vec<(String, String)>, url: String, size: u64) -> Self {
        Self {
            status,
            headers,
            url,
            body: Body::Saved(size),
        }
    }

    /// The size of a body the transport wrote to the hop's `download_to`.
    pub fn saved_size(&self) -> Option<u64> {
        match self.body {
            Body::Saved(size) => Some(size),
            _ => None,
        }
    }

    /// The first header with this name, ignoring case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The body's size when known: a whole body's length, or the
    /// `Content-Length` of one still streaming.
    pub fn content_length(&self) -> Option<u64> {
        match &self.body {
            Body::Whole(bytes) => Some(bytes.len() as u64),
            Body::Saved(size) => Some(*size),
            #[cfg(feature = "reqwest")]
            Body::Stream(response, _) => response.content_length(),
        }
    }

    /// The status, headers and URL, with an empty body.
    pub fn head(&self) -> ProtoResponse {
        ProtoResponse {
            status: self.status,
            headers: self.headers.clone(),
            url: self.url.clone(),
            body: Vec::new(),
        }
    }

    /// The next part of the body; `None` at the end.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        match &mut self.body {
            Body::Whole(bytes) if bytes.is_empty() => Ok(None),
            Body::Whole(bytes) => Ok(Some(std::mem::take(bytes))),
            Body::Saved(_) => Ok(None),
            #[cfg(feature = "reqwest")]
            Body::Stream(response, span) => match response.chunk().await {
                Ok(chunk) => Ok(chunk.map(|bytes| bytes.to_vec())),
                Err(error) => Err(record_reqwest_error(span, error)),
            },
        }
    }

    /// The whole body.
    pub async fn bytes(self) -> Result<Vec<u8>, TransportError> {
        match self.body {
            Body::Whole(bytes) => Ok(bytes),
            Body::Saved(_) => Ok(Vec::new()),
            #[cfg(feature = "reqwest")]
            Body::Stream(response, span) => match response.bytes().await {
                Ok(bytes) => Ok(bytes.to_vec()),
                Err(error) => Err(record_reqwest_error(&span, error)),
            },
        }
    }

    /// The whole answer, body read.
    pub async fn read(self) -> Result<ProtoResponse, TransportError> {
        let mut head = self.head();
        head.body = self.bytes().await?;
        Ok(head)
    }
}

pub type HopFuture<'a> =
    Pin<Box<dyn Future<Output = Result<HopResponse, TransportError>> + Send + 'a>>;

/// Sends one hop.
pub trait Transport: Send + Sync + fmt::Debug {
    fn send(&self, hop: Hop) -> HopFuture<'_>;

    /// Waits `duration` before a retry; by default on [`crate::sync::sleep`]'s timer thread.
    fn pause(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(crate::sync::sleep(duration))
    }
}

#[cfg(feature = "reqwest")]
impl From<reqwest::Error> for TransportError {
    fn from(error: reqwest::Error) -> Self {
        let (timeout, connect) = (error.is_timeout(), error.is_connect());
        let reason = error.without_url().to_string();
        if timeout {
            Self::Timeout(reason)
        } else if connect {
            Self::Connect(reason)
        } else {
            Self::Other(reason)
        }
    }
}

/// reqwest with a shared pool ([`super::http::shared_client`]). The body
/// streams.
#[cfg(feature = "reqwest")]
#[derive(Debug)]
pub(crate) struct Reqwest(pub(crate) reqwest::Client);

#[cfg(feature = "reqwest")]
fn sanitize_client_path(path: &str) -> std::borrow::Cow<'_, str> {
    const GMAIL_MESSAGES: &str = "/gmail/v1/users/me/messages/";
    if let Some(rest) = path.strip_prefix(GMAIL_MESSAGES)
        && !rest.is_empty()
    {
        return match rest.split_once('/') {
            Some((_, suffix)) if !suffix.is_empty() => {
                std::borrow::Cow::Owned(format!("{GMAIL_MESSAGES}{{id}}/{suffix}"))
            }
            _ => std::borrow::Cow::Borrowed("/gmail/v1/users/me/messages/{id}"),
        };
    }
    std::borrow::Cow::Borrowed(path)
}

#[cfg(feature = "reqwest")]
fn record_reqwest_error(span: &tracing::Span, error: reqwest::Error) -> TransportError {
    let kind = if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_body() {
        "body"
    } else if error.is_decode() {
        "decode"
    } else {
        "transport"
    };
    let transport_error: TransportError = error.into();
    span.record("error.type", kind);
    span.record("otel.status_code", "ERROR");
    span.record(
        "otel.status_description",
        tracing::field::display(&transport_error),
    );
    transport_error
}

#[cfg(feature = "reqwest")]
impl Transport for Reqwest {
    fn pause(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(tokio::time::sleep(duration))
    }

    fn send(&self, hop: Hop) -> HopFuture<'_> {
        use tracing::Instrument as _;

        Box::pin(async move {
            let method = reqwest::Method::from_bytes(hop.method.as_bytes())
                .map_err(|_| TransportError::Other(format!("bad method {}", hop.method)))?;
            // The connect timeout is the client's (one client per timeout pair).
            let mut builder = self
                .0
                .request(method, &hop.url)
                .timeout(hop.timeout)
                .body(hop.body);
            for (name, value) in &hop.headers {
                builder = builder.header(name, value);
            }
            let request = builder.build()?;
            let req_method = request.method().as_str().to_owned();
            let scheme = request.url().scheme().to_owned();
            let host = request.url().host_str().unwrap_or("unknown").to_owned();
            let port = request.url().port_or_known_default().map(i64::from);
            // Strip query string and normalize Gmail message IDs so secrets and high-cardinality
            // identifiers never enter traces.
            let path = sanitize_client_path(request.url().path()).into_owned();
            let span_name = format!("{req_method} {host}");
            let span = tracing::info_span!(
                "http.client.request",
                otel.name = %span_name,
                otel.kind = "client",
                http.request.method = %req_method,
                server.address = %host,
                server.port = port,
                url.scheme = %scheme,
                url.path = %path,
                http.response.status_code = tracing::field::Empty,
                error.type = tracing::field::Empty,
                otel.status_code = tracing::field::Empty,
                otel.status_description = tracing::field::Empty,
            );
            let body_span = span.clone();
            async move {
                let response = match self.0.execute(request).await {
                    Ok(response) => response,
                    Err(error) => {
                        return Err(record_reqwest_error(&tracing::Span::current(), error));
                    }
                };
                let status = response.status();
                let current = tracing::Span::current();
                current.record("http.response.status_code", i64::from(status.as_u16()));
                if status.is_client_error() || status.is_server_error() {
                    current.record("error.type", status.as_str());
                    current.record("otel.status_code", "ERROR");
                }
                Ok(HopResponse {
                    status: status.as_u16(),
                    headers: response
                        .headers()
                        .iter()
                        .map(|(name, value)| {
                            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                            (name.as_str().to_string(), value)
                        })
                        .collect(),
                    url: response.url().to_string(),
                    body: Body::Stream(response, body_span),
                })
            }
            .instrument(span)
            .await
        })
    }
}

#[cfg(all(test, feature = "reqwest"))]
mod tests {
    use super::sanitize_client_path;

    #[test]
    fn sanitize_client_path_normalizes_gmail_message_ids() {
        assert_eq!(
            sanitize_client_path("/gmail/v1/users/me/messages/192a3bc4def"),
            "/gmail/v1/users/me/messages/{id}"
        );
        assert_eq!(
            sanitize_client_path("/gmail/v1/users/me/messages/192a3bc4def/trash"),
            "/gmail/v1/users/me/messages/{id}/trash"
        );
        assert_eq!(
            sanitize_client_path("/gmail/v1/users/me/messages"),
            "/gmail/v1/users/me/messages"
        );
        assert_eq!(sanitize_client_path("/vtop/content"), "/vtop/content");
    }
}
