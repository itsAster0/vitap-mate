//! Axum HTTP helpers and OpenTelemetry HTTP instrumentation shared by server crates
//! (`vtop-engine`, `vtop-verifier`, `vtop-mcp`).

use axum::Json;
use axum::extract::{MatchedPath, Request};
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::{MethodRouter, get};
use opentelemetry::global;
use opentelemetry_http::{HeaderExtractor, HeaderInjector};
use tracing::Instrument;
use tracing_opentelemetry::OpenTelemetrySpanExt;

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

/// Redacts sensitive or high-cardinality path segments (such as `/mcp/<access-key>` or
/// `/v1/session/requests/<id>`) before recording paths or routes in telemetry spans.
pub fn sanitize_path(path: &str) -> &str {
    if path.starts_with("/mcp/") && path.len() > "/mcp/".len() {
        "/mcp/{key}"
    } else if path.starts_with("/v1/session/requests/")
        && path.len() > "/v1/session/requests/".len()
    {
        "/v1/session/requests/{id}"
    } else {
        path
    }
}

fn valid_flow_header(headers: &HeaderMap) -> Option<&str> {
    const MAX_FLOW_LEN: usize = 64;
    let text = headers.get("x-vtop-flow")?.to_str().ok()?;
    let ok = !text.is_empty()
        && text.len() <= MAX_FLOW_LEN
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'));
    ok.then_some(text)
}

fn reqwest_error_type(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_request() {
        "request"
    } else if error.is_body() {
        "body"
    } else if error.is_decode() {
        "decode"
    } else {
        "transport"
    }
}

/// Axum middleware that extracts incoming W3C `traceparent`/`tracestate` headers and opens a
/// low-cardinality `SERVER` OpenTelemetry span for the request.
///
/// Skips `/healthz` probes so periodic liveness checks do not flood traces, and never records
/// query strings or secret path parameters (such as `/mcp/<key>` or `?ticket=...`).
pub async fn otel_middleware(request: Request, next: Next) -> Response {
    if request.uri().path() == "/healthz" {
        return next.run(request).await;
    }

    let parent_cx = global::get_text_map_propagator(|propagator| {
        propagator.extract(&HeaderExtractor(request.headers()))
    });

    let method = request.method().clone();
    let safe_path = sanitize_path(request.uri().path()).to_owned();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| sanitize_path(matched.as_str()).to_owned())
        .unwrap_or_else(|| safe_path.clone());
    let flow = valid_flow_header(request.headers()).map(str::to_owned);
    let span_name = format!("{method} {route}");

    let span = tracing::info_span!(
        "http.server.request",
        otel.name = %span_name,
        otel.kind = "server",
        http.request.method = %method,
        http.route = %route,
        url.path = %safe_path,
        vtop.flow = tracing::field::Empty,
        http.response.status_code = tracing::field::Empty,
        error.type = tracing::field::Empty,
        otel.status_code = tracing::field::Empty,
        otel.status_description = tracing::field::Empty,
    );
    if let Some(flow) = flow {
        span.record("vtop.flow", tracing::field::display(flow));
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "setting an OpenTelemetry parent context fails only when tracing-opentelemetry is inactive"
    )]
    let _ = span.set_parent(parent_cx);

    let response = next.run(request).instrument(span.clone()).await;
    let status = response.status();
    span.record("http.response.status_code", i64::from(status.as_u16()));
    if status.is_server_error() {
        span.record("error.type", status.as_str());
        span.record("otel.status_code", "ERROR");
    }
    response
}

/// Sends an outgoing `reqwest` request inside an OpenTelemetry `CLIENT` span, stripping query
/// strings and optionally injecting W3C `traceparent`/`tracestate` headers when `propagate` is
/// `true` (used for internal service-to-service calls).
pub async fn send_traced(
    client: &reqwest::Client,
    builder: reqwest::RequestBuilder,
    propagate: bool,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut request = builder.build()?;
    let method = request.method().as_str().to_owned();
    let scheme = request.url().scheme().to_owned();
    let host = request.url().host_str().unwrap_or("unknown").to_owned();
    let port = request.url().port_or_known_default().map(i64::from);
    let path = sanitize_path(request.url().path()).to_owned();
    let span_name = format!("{method} {host}");

    let span = tracing::info_span!(
        "http.client.request",
        otel.name = %span_name,
        otel.kind = "client",
        http.request.method = %method,
        server.address = %host,
        server.port = port,
        url.scheme = %scheme,
        url.path = %path,
        http.response.status_code = tracing::field::Empty,
        error.type = tracing::field::Empty,
        otel.status_code = tracing::field::Empty,
        otel.status_description = tracing::field::Empty,
    );

    async move {
        if propagate {
            let cx = tracing::Span::current().context();
            global::get_text_map_propagator(|propagator| {
                propagator.inject_context(&cx, &mut HeaderInjector(request.headers_mut()));
            });
        }
        match client.execute(request).await {
            Ok(response) => {
                let status = response.status();
                let current = tracing::Span::current();
                current.record("http.response.status_code", i64::from(status.as_u16()));
                // Per OTel HTTP semconv, CLIENT spans treat both 4xx and 5xx as errors.
                if status.is_client_error() || status.is_server_error() {
                    current.record("error.type", status.as_str());
                    current.record("otel.status_code", "ERROR");
                }
                Ok(response)
            }
            Err(error) => {
                let current = tracing::Span::current();
                current.record("error.type", reqwest_error_type(&error));
                current.record("otel.status_code", "ERROR");
                let error = error.without_url();
                current.record("otel.status_description", tracing::field::display(&error));
                Err(error)
            }
        }
    }
    .instrument(span)
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{HeaderValue, Request, StatusCode};
    use axum::middleware;
    use http_body_util::BodyExt;
    use opentelemetry::trace::{SpanKind, TraceId, TracerProvider as _};
    use opentelemetry_sdk::error::OTelSdkResult;
    use opentelemetry_sdk::propagation::TraceContextPropagator;
    use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanExporter};
    use tower::ServiceExt;
    use tracing::instrument::WithSubscriber as _;
    use tracing_subscriber::layer::SubscriberExt as _;

    #[derive(Clone, Default, Debug)]
    struct CaptureExporter {
        spans: Arc<Mutex<Vec<SpanData>>>,
    }

    impl SpanExporter for CaptureExporter {
        async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
            if let Ok(mut spans) = self.spans.lock() {
                spans.extend(batch);
            }
            Ok(())
        }
    }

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

    #[test]
    fn sanitize_path_redacts_sensitive_and_high_cardinality_paths() {
        assert_eq!(sanitize_path("/mcp"), "/mcp");
        assert_eq!(sanitize_path("/mcp/"), "/mcp/");
        assert_eq!(sanitize_path("/mcp/vtm_secret123"), "/mcp/{key}");
        assert_eq!(
            sanitize_path("/v1/session/requests/req_abc123"),
            "/v1/session/requests/{id}"
        );
        assert_eq!(sanitize_path("/proof/v2"), "/proof/v2");
        assert_eq!(sanitize_path("/engine/session"), "/engine/session");
    }

    #[tokio::test]
    async fn healthz_returns_no_store_json_and_emits_no_span() {
        let exporter = CaptureExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(exporter.clone())
            .build();
        let tracer = provider.tracer("vmate-server-test");
        let subscriber =
            tracing_subscriber::registry().with(tracing_opentelemetry::layer().with_tracer(tracer));

        let app: Router = Router::new()
            .route("/healthz", healthz("demo-service"))
            .layer(middleware::from_fn(otel_middleware));
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .header(
                        "traceparent",
                        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .with_subscriber(subscriber)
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
        provider.force_flush().unwrap();
        assert!(
            exporter.spans.lock().unwrap().is_empty(),
            "expected /healthz to emit no OpenTelemetry spans"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn otel_middleware_and_send_traced_continue_trace_and_redact_secrets() {
        global::set_text_map_propagator(TraceContextPropagator::new());
        let exporter = CaptureExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(exporter.clone())
            .build();
        let tracer = provider.tracer("vmate-server-test");
        let subscriber =
            tracing_subscriber::registry().with(tracing_opentelemetry::layer().with_tracer(tracer));

        // Downstream echo server capturing the propagated `traceparent` header.
        let received_tp: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let received_tp_clone = received_tp.clone();
        let downstream = Router::new().route(
            "/internal/ping",
            get(move |headers: HeaderMap| {
                let slot = received_tp_clone.clone();
                async move {
                    let tp = headers
                        .get("traceparent")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    *slot.lock().unwrap() = tp;
                    "pong"
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            drop(axum::serve(listener, downstream).await);
        });

        let trace_id = "4bf92f3577b34da6a3ce929d0e0e4736";
        let parent_id = "00f067aa0ba902b7";
        let incoming_tp = format!("00-{trace_id}-{parent_id}-01");
        let client = crate::telemetry::build_otlp_http_client().unwrap();
        let downstream_url = format!("http://{addr}/internal/ping?secret=should_not_leak");

        let app: Router = Router::new()
            .route(
                "/mcp/{key}",
                get(move || {
                    let client = client.clone();
                    let url = downstream_url.clone();
                    async move {
                        let resp = send_traced(&client, client.get(url), true).await.unwrap();
                        assert_eq!(resp.status(), StatusCode::OK);
                        "ok"
                    }
                }),
            )
            .layer(middleware::from_fn(otel_middleware));

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/mcp/vtm_topsecret?ticket=supersecret")
                    .header("traceparent", incoming_tp)
                    .body(Body::empty())
                    .unwrap(),
            )
            .with_subscriber(subscriber)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        provider.force_flush().unwrap();
        server_task.abort();

        let spans = exporter.spans.lock().unwrap();
        let server_span = spans
            .iter()
            .find(|s| s.span_kind == SpanKind::Server)
            .expect("expected SERVER span");
        let client_span = spans
            .iter()
            .find(|s| s.span_kind == SpanKind::Client)
            .expect("expected CLIENT span");

        let expected_trace = TraceId::from_hex(trace_id).unwrap();
        assert_eq!(server_span.span_context.trace_id(), expected_trace);
        assert_eq!(client_span.span_context.trace_id(), expected_trace);
        assert_eq!(
            client_span.parent_span_id,
            server_span.span_context.span_id()
        );

        let downstream_tp = received_tp
            .lock()
            .unwrap()
            .clone()
            .expect("traceparent sent");
        assert!(
            downstream_tp.starts_with(&format!("00-{trace_id}-")),
            "unexpected downstream traceparent: {downstream_tp}"
        );

        // Ensure neither the access key nor query secrets appear in any span name or attribute.
        for span in spans.iter() {
            assert!(!span.name.contains("vtm_topsecret"));
            assert!(!span.name.contains("supersecret"));
            assert!(!span.name.contains("should_not_leak"));
            for kv in &span.attributes {
                let rendered = kv.value.as_str();
                assert!(!rendered.contains("vtm_topsecret"), "leaked key in {kv:?}");
                assert!(!rendered.contains("supersecret"), "leaked ticket in {kv:?}");
                assert!(
                    !rendered.contains("should_not_leak"),
                    "leaked query in {kv:?}"
                );
            }
        }
    }
}
