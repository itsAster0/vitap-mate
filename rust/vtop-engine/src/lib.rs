//! The engine: all VTOP work for the backend, nothing stored. It checks
//! whose a session is, seals saved credentials, signs in with them (the OTP
//! from forwarded mail, or from Gmail) and serves the MCP tools. See `engine`.

#![forbid(unsafe_code)]

pub mod config;
pub mod engine;
pub mod error;
pub mod fakes;
pub mod gmail;
pub mod login;
pub mod vault;
pub mod verify;

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, MatchedPath, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use tokio::sync::Semaphore;
use tower_http::compression::CompressionLayer;
use tracing::Instrument;

use config::Config;
use gmail::GmailRefresher;
use login::ForwardedLogin;
use vault::Sealer;
use verify::SessionVerifier;

/// The swappable parts: real ones in `main`, in-memory ones in tests.
pub struct Parts {
    pub forwarded_login: Arc<dyn ForwardedLogin>,
    pub verifier: Arc<dyn SessionVerifier>,
    pub gmail: Arc<dyn GmailRefresher>,
}

pub struct AppState {
    pub config: Config,
    pub verifier: Arc<dyn SessionVerifier>,
    pub forwarded_login: Arc<dyn ForwardedLogin>,
    /// Turns saved Gmail access into access tokens.
    pub gmail: Arc<dyn GmailRefresher>,
    /// Evicts in-memory MCP session and key caches when storage changes or keys are revoked.
    pub mcp_evictor: Option<vtop_mcp::McpEvictor>,
    sealer: Sealer,
}

impl AppState {
    pub fn new(config: Config, parts: Parts) -> Self {
        Self {
            sealer: Sealer::new(config.vault_key),
            verifier: parts.verifier,
            forwarded_login: parts.forwarded_login,
            gmail: parts.gmail,
            mcp_evictor: None,
            config,
        }
    }

    /// Wires the MCP cache evictor so `POST /engine/mcp/evict` drops cached sessions and keys.
    pub fn with_mcp_evictor(mut self, evictor: vtop_mcp::McpEvictor) -> Self {
        self.mcp_evictor = Some(evictor);
        self
    }

    /// Seals account fields with `VAULT_KEY`.
    pub fn accounts_sealer(&self) -> &Sealer {
        &self.sealer
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    let limits = RouterLimits::for_config(&state.config);
    build_router(state, None, limits)
}

/// Engine routes merged with `/mcp`, with shared body limits, compression,
/// concurrency/timeout guards, and access logging applied to every route.
pub fn router_with_mcp(state: Arc<AppState>, mcp: Router) -> Router {
    let limits = RouterLimits::for_config(&state.config);
    build_router(state, Some(mcp), limits)
}

#[derive(Clone, Copy)]
pub(crate) struct RouterLimits {
    pub(crate) max_body_bytes: usize,
    pub(crate) max_in_flight: usize,
    pub(crate) request_timeout: Duration,
}

impl RouterLimits {
    pub(crate) fn for_config(config: &Config) -> Self {
        Self {
            max_body_bytes: MAX_BODY_BYTES,
            max_in_flight: MAX_IN_FLIGHT,
            request_timeout: config
                .otp_wait
                .saturating_add(OTP_TIMEOUT_HEADROOM)
                .max(MIN_REQUEST_TIMEOUT),
        }
    }
}

pub(crate) fn build_router(
    state: Arc<AppState>,
    mcp: Option<Router>,
    limits: RouterLimits,
) -> Router {
    let mut protected = Router::new()
        .route(vmate_shared::engine::SESSION, post(engine::session))
        .route(vmate_shared::engine::SEAL, post(engine::seal))
        .route(vmate_shared::engine::LOGIN, post(engine::login))
        .route(vmate_shared::engine::MCP_EVICT, post(engine::mcp_evict))
        .route(
            vmate_shared::engine::OWNER_HASH,
            post(engine::owner_hash_of),
        )
        .with_state(state);
    if let Some(mcp) = mcp {
        protected = protected.merge(mcp);
    }
    let guard = RequestGuard {
        in_flight: Arc::new(Semaphore::new(limits.max_in_flight)),
        timeout: limits.request_timeout,
    };
    let protected = protected
        .layer(DefaultBodyLimit::max(limits.max_body_bytes))
        .layer(middleware::from_fn_with_state(
            limits.max_body_bytes,
            enforce_body_limit,
        ))
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn_with_state(guard, limit_and_timeout));

    // Mount `/healthz` outside `limit_and_timeout` so saturation never returns 503 to
    // liveness probes and triggers cascading restarts.
    Router::new()
        .route("/healthz", vmate_server::healthz("vtop-engine"))
        .merge(protected)
        .layer(middleware::from_fn(access_log))
        .layer(middleware::from_fn(vmate_server::otel_middleware))
}

/// Request bodies are small JSON objects; refuse anything bigger.
const MAX_BODY_BYTES: usize = 64 * 1024;
/// Bound concurrent in-flight HTTP requests so slow upstreams cannot exhaust memory.
const MAX_IN_FLIGHT: usize = 64;
/// Minimum outer request deadline covering login OTP waits and MCP tool calls.
const MIN_REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
/// Headroom added on top of `OTP_WAIT_SECS` for OAuth/VTOP hops around OTP delivery.
const OTP_TIMEOUT_HEADROOM: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct RequestGuard {
    in_flight: Arc<Semaphore>,
    timeout: Duration,
}

fn payload_too_large() -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(serde_json::json!({
            "code": "too_large",
            "error": "request body exceeds size limit"
        })),
    )
        .into_response()
}

enum BodyReadError {
    TooLarge,
    Read,
}

async fn read_bounded_body(body: Body, max_bytes: usize) -> Result<Vec<u8>, BodyReadError> {
    use axum::body::HttpBody as _;

    if u64::try_from(max_bytes).is_ok_and(|limit| body.size_hint().lower() > limit) {
        return Err(BodyReadError::TooLarge);
    }
    let mut bytes = Vec::new();
    let mut body = std::pin::pin!(body);
    while let Some(frame) = std::future::poll_fn(|cx| body.as_mut().poll_frame(cx)).await {
        let frame = frame.map_err(|_| BodyReadError::Read)?;
        if let Ok(chunk) = frame.into_data() {
            if bytes.len().saturating_add(chunk.len()) > max_bytes {
                return Err(BodyReadError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
    }
    Ok(bytes)
}

/// Enforces `max_bytes` for all routes, including nested Tower services like `/mcp`
/// that read the raw body instead of Axum's `DefaultBodyLimit`-aware extractors.
async fn enforce_body_limit(
    State(max_bytes): State<usize>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(len) = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        && len > max_bytes
    {
        tracing::Span::current().record("error.type", "too_large");
        return payload_too_large();
    }
    let (parts, body) = request.into_parts();
    let bytes = match read_bounded_body(body, max_bytes).await {
        Ok(bytes) => bytes,
        Err(BodyReadError::TooLarge) => {
            tracing::Span::current().record("error.type", "too_large");
            return payload_too_large();
        }
        Err(BodyReadError::Read) => {
            tracing::Span::current().record("error.type", "bad_request");
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "code": "bad_request",
                    "error": "failed to read request body"
                })),
            )
                .into_response();
        }
    };
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

async fn limit_and_timeout(
    State(guard): State<RequestGuard>,
    request: Request,
    next: Next,
) -> Response {
    let Ok(_permit) = guard.in_flight.clone().try_acquire_owned() else {
        tracing::Span::current().record("error.type", "overloaded");
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "code": "overloaded",
                "error": "server is busy; try again"
            })),
        )
            .into_response();
    };
    match tokio::time::timeout(guard.timeout, next.run(request)).await {
        Ok(response) => response,
        Err(_) => {
            tracing::Span::current().record("error.type", "request_timeout");
            (
                StatusCode::GATEWAY_TIMEOUT,
                Json(serde_json::json!({
                    "code": "request_timeout",
                    "error": "request timed out"
                })),
            )
                .into_response()
        }
    }
}

/// Logs method, route, status and latency, inside a `request` span that
/// carries the caller's `flow` and `regno` (Convex sends them as
/// `x-vtop-flow` and `x-vtop-regno`), so every line the handler writes can
/// be matched to the phone's own log. Never headers or bodies, which carry
/// cookies, passwords and tokens.
async fn access_log(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "-".into(), |path| path.as_str().to_string());
    let [via, request_id] = [("x-via", "https"), ("x-request-id", "-")].map(|(name, none)| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or(none)
            .to_owned()
    });
    let [flow, regno] = [(FLOW_HEADER, MAX_FLOW_LEN), (REGNO_HEADER, MAX_REGNO_LEN)]
        .map(|(name, max)| trace_value(request.headers().get(name), max));
    // Kept on `vtop_engine::access` (excluded from OTel export) so stdout logs carry `flow` and
    // `regno` without duplicating `otel_middleware`'s `SERVER` span or exporting student `regno`.
    let span = tracing::info_span!(
        target: "vtop_engine::access",
        "request",
        flow = tracing::field::Empty,
        regno = tracing::field::Empty
    );
    if let Some(flow) = &flow {
        span.record("flow", tracing::field::display(flow));
    }
    if let Some(regno) = &regno {
        span.record("regno", tracing::field::display(regno));
    }
    let started = Instant::now();
    let response = next.run(request).instrument(span.clone()).await;
    span.in_scope(|| {
        tracing::info!(
            target: "vtop_engine::access",
            "{method} {route} {} {}ms via={via} request_id={request_id}",
            response.status().as_u16(),
            started.elapsed().as_millis()
        );
    });
    response
}

/// The flow id and registration number Convex puts on its engine calls.
pub const FLOW_HEADER: &str = "x-vtop-flow";
pub const REGNO_HEADER: &str = "x-vtop-regno";
const MAX_FLOW_LEN: usize = 64;
const MAX_REGNO_LEN: usize = 20;

/// A trace header's value, if it is short and only letters, digits and
/// `-_.:`. Anything else is dropped rather than logged: the header is the
/// caller's to set, and a log line must not carry what it was not meant to.
pub fn trace_value(value: Option<&axum::http::HeaderValue>, max: usize) -> Option<String> {
    let text = value?.to_str().ok()?;
    let fits = !text.is_empty()
        && text.len() <= max
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'));
    fits.then(|| text.to_owned())
}
