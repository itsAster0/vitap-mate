//! Axum HTTP helpers shared by HTTP server crates (`vtop-engine`, `vtop-verifier`, `vtop-mcp`).

use axum::Json;
use axum::http::{HeaderMap, header};
use axum::routing::{MethodRouter, get};

/// Returns a `GET` handler answering `{ "status": "ok", "service": service }` with
/// `Cache-Control: no-store`.
pub fn healthz<S: Clone + Send + Sync + 'static>(service: &'static str) -> MethodRouter<S> {
    get(move || async move {
        (
            [(header::CACHE_CONTROL, "no-store")],
            Json(serde_json::json!({ "status": "ok", "service": service })),
        )
    })
}

/// Extracts a trimmed, non-empty bearer token from `Authorization: Bearer <token>`.
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{HeaderValue, Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[test]
    fn bearer_token_parses_valid_headers() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer_token(&headers), None);

        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer_token(&headers), None);

        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer   "));
        assert_eq!(bearer_token(&headers), None);

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer  secret-token "),
        );
        assert_eq!(bearer_token(&headers), Some("secret-token"));
    }

    #[tokio::test]
    async fn healthz_returns_no_store_json() {
        let app: Router = Router::new().route("/healthz", healthz("demo-service"));
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "status": "ok", "service": "demo-service" })
        );
    }
}
