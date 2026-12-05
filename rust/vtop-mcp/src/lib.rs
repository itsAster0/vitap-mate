//! MCP server for VTOP: Claude Code calls tools here; sessions come from
//! vtop-engine, data from vtop-client. Never sees a password.

#![forbid(unsafe_code)]

pub mod analytics;
pub mod bridge;
pub mod outings;
pub mod prompts;
pub mod tools;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};

use bridge::SessionSource;
use tools::{Caller, VtopTools};

const MAX_KNOWN_KEYS: usize = 1_024;

struct KeyEntry {
    checked_at: Instant,
    order: u64,
}

#[derive(Default)]
struct KeyCacheState {
    known: HashMap<String, KeyEntry>,
    clock: u64,
}

/// Key checks answered by the bridge, kept for a while so each tool call
/// does not ask again. Lost on sleep, which costs one call.
struct KeyCache {
    source: Arc<dyn SessionSource>,
    ttl: Duration,
    max_entries: usize,
    state: Mutex<KeyCacheState>,
}

impl KeyCache {
    fn new(source: Arc<dyn SessionSource>, ttl: Duration, max_entries: usize) -> Self {
        Self {
            source,
            ttl,
            max_entries,
            state: Mutex::new(KeyCacheState::default()),
        }
    }

    async fn check(&self, key: &str) -> Result<bool, String> {
        let hash = hex_sha256(key);
        let now = Instant::now();
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state
                .known
                .retain(|_, entry| now.duration_since(entry.checked_at) < self.ttl);
            if state.known.contains_key(&hash) {
                return Ok(true);
            }
        }
        let valid = self.source.whoami(key).await?.is_some();
        if valid && self.max_entries > 0 {
            let checked_at = Instant::now();
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state
                .known
                .retain(|_, entry| checked_at.duration_since(entry.checked_at) < self.ttl);
            if !state.known.contains_key(&hash) {
                while state.known.len() >= self.max_entries {
                    let Some(oldest) = state
                        .known
                        .iter()
                        .min_by_key(|(_, entry)| entry.order)
                        .map(|(k, _)| k.clone())
                    else {
                        break;
                    };
                    state.known.remove(&oldest);
                }
            }
            state.clock = state.clock.saturating_add(1);
            let order = state.clock;
            state.known.insert(hash, KeyEntry { checked_at, order });
            debug_assert!(state.known.len() <= self.max_entries);
        }
        Ok(valid)
    }

    fn evict_hashes(&self, key_hashes: &[String]) -> usize {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut removed = 0;
        for hash in key_hashes {
            if state.known.remove(hash).is_some() {
                removed += 1;
            }
        }
        removed
    }
}

/// Handle for evicting cached MCP sessions and key-check entries by SHA-256 hex key hash.
#[derive(Clone)]
pub struct McpEvictor {
    keys: Arc<KeyCache>,
    sessions: Option<Arc<bridge::CachedSessions>>,
}

impl McpEvictor {
    pub async fn evict(&self, key_hashes: &[String]) -> usize {
        let mut removed = self.keys.evict_hashes(key_hashes);
        if let Some(sessions) = &self.sessions {
            removed += sessions.evict_hashes(key_hashes);
        }
        removed
    }
}

pub(crate) fn hex_sha256(value: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn require_bearer(
    State(cache): State<Arc<KeyCache>>,
    mut request: Request,
    next: Next,
) -> Response {
    // The key comes from `Authorization: Bearer`, or from the path
    // (`/mcp/<key>`) for agents that only take a URL. The header wins.
    let from_header = vmate_server::bearer_token(request.headers());
    let from_path = request
        .uri()
        .path()
        .strip_prefix("/mcp/")
        .map(|rest| rest.split('/').next().unwrap_or_default().trim())
        .filter(|key| !key.is_empty());
    let presented = from_header.or(from_path).unwrap_or_default().to_string();
    let unauthorized = || {
        (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
            Json(serde_json::json!({
                "error": "missing, unknown or revoked access key; send it as `Authorization: Bearer vtm_…` or in the URL as `/mcp/vtm_…`"
            })),
        )
            .into_response()
    };
    if presented.is_empty() {
        return unauthorized();
    }
    match cache.check(&presented).await {
        Ok(true) => {}
        Ok(false) => return unauthorized(),
        Err(error) => {
            tracing::warn!("key check failed: {error}");
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({ "error": "bridge unavailable" })),
            )
                .into_response();
        }
    }
    // Convex sets `x-forwarded-for` to the one address the `/mcp` call came from.
    let ip = (request.headers().get("x-forwarded-for"))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|ip| !ip.is_empty())
        .map(String::from);
    request
        .extensions_mut()
        .insert(Caller { key: presented, ip });
    next.run(request).await
}

/// Key checks are cached for five minutes.
pub fn router(source: Arc<dyn SessionSource>) -> Router {
    router_with_cache(source, Duration::from_secs(300))
}

pub fn router_with_cache(source: Arc<dyn SessionSource>, key_ttl: Duration) -> Router {
    Router::new()
        .route("/healthz", vmate_server::healthz("vtop-mcp"))
        .merge(mcp_router(source, key_ttl))
}

/// Only `/mcp` (and `/mcp/<key>`), for a service that has its own health
/// route: the engine serves the tools itself this way.
pub fn mcp_router(source: Arc<dyn SessionSource>, key_ttl: Duration) -> Router {
    mcp_router_inner(source, None, key_ttl).0
}

/// Like [`mcp_router`], returning an [`McpEvictor`] wired to both the session
/// RAM cache and the key-check cache.
pub fn mcp_router_with_evictor(
    sessions: Arc<bridge::CachedSessions>,
    key_ttl: Duration,
) -> (Router, McpEvictor) {
    mcp_router_inner(sessions.clone(), Some(sessions), key_ttl)
}

fn mcp_router_inner(
    source: Arc<dyn SessionSource>,
    sessions: Option<Arc<bridge::CachedSessions>>,
    key_ttl: Duration,
) -> (Router, McpEvictor) {
    let cache = Arc::new(KeyCache::new(source.clone(), key_ttl, MAX_KNOWN_KEYS));
    let evictor = McpEvictor {
        keys: cache.clone(),
        sessions,
    };
    // Stateless: nothing lives in memory between requests, so Railway's
    // app sleeping loses nothing. The bearer key guards the endpoint, so
    // the Host allow-list (meant for localhost servers) is off.
    let mcp_config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        .disable_allowed_hosts();
    let mcp = StreamableHttpService::new(
        move || Ok(VtopTools::new(source.clone())),
        Arc::new(NeverSessionManager::default()),
        mcp_config,
    );
    let router = Router::new()
        .nest_service("/mcp", mcp)
        // Only `/mcp`: other paths of a service that merges this stay 404.
        .route_layer(middleware::from_fn_with_state(cache, require_bearer));
    (router, evictor)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use vtop_client::SessionState;

    use super::*;
    use crate::bridge::Identity;

    #[derive(Default)]
    struct CountingWhoami {
        calls: AtomicUsize,
    }

    #[async_trait]
    impl SessionSource for CountingWhoami {
        async fn whoami(&self, _key: &str) -> Result<Option<Identity>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(Some(Identity {
                registration_number: "22BCE0001".into(),
                key_label: None,
                semester_id: None,
                outings: false,
                session: false,
            }))
        }
        async fn session(&self, _key: &str, _ip: Option<&str>) -> Result<SessionState, String> {
            Err("unused".into())
        }
        async fn expire(&self, _key: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn key_cache_caps_entries_by_evicting_oldest() {
        let source = Arc::new(CountingWhoami::default());
        let cache = KeyCache::new(source.clone(), Duration::from_secs(60), 2);
        assert!(cache.check("k1").await.unwrap());
        assert!(cache.check("k2").await.unwrap());
        assert_eq!(source.calls.load(Ordering::SeqCst), 2);
        // Inserting k3 evicts the oldest entry (k1).
        assert!(cache.check("k3").await.unwrap());
        assert_eq!(source.calls.load(Ordering::SeqCst), 3);
        // k2 and k3 remain cached.
        assert!(cache.check("k2").await.unwrap());
        assert!(cache.check("k3").await.unwrap());
        assert_eq!(source.calls.load(Ordering::SeqCst), 3);
        // k1 was evicted and requires a fresh whoami call.
        assert!(cache.check("k1").await.unwrap());
        assert_eq!(source.calls.load(Ordering::SeqCst), 4);
    }
}
