//! OpenTelemetry trace export integrated with `tracing-subscriber`.
//!
//! Reads standard `OTEL_*` environment variables (`OTEL_EXPORTER_OTLP_ENDPOINT`,
//! `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_PROTOCOL`,
//! `OTEL_EXPORTER_OTLP_HEADERS`, `OTEL_SERVICE_NAME`, `OTEL_SERVICE_VERSION`,
//! `OTEL_TRACES_EXPORTER`) without hardcoding any endpoint, protocol, or header.

use std::io::IsTerminal;
use std::sync::Arc;
use std::time::Duration;

use opentelemetry::propagation::TextMapCompositePropagator;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry::{KeyValue, global};
use opentelemetry_http::{Bytes, HttpClient, HttpError, Request, Response};
use opentelemetry_otlp::WithHttpConfig as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::{OTelSdkError, OTelSdkResult};
use opentelemetry_sdk::propagation::{BaggagePropagator, TraceContextPropagator};
use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanExporter};
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Keeps the OpenTelemetry tracer provider alive and flushes pending spans on shutdown.
#[must_use = "keep the telemetry guard alive until server shutdown and call shutdown_async() before exit"]
pub struct TelemetryGuard {
    provider: Option<SdkTracerProvider>,
}

impl TelemetryGuard {
    /// Flushes and shuts down the tracer provider off the async worker pool so `TokioOtlpClient`
    /// exports never deadlock against the calling Tokio worker.
    pub async fn shutdown_async(mut self) {
        let Some(provider) = self.provider.take() else {
            return;
        };
        match tokio::time::timeout(
            SHUTDOWN_TIMEOUT,
            tokio::task::spawn_blocking(move || provider.shutdown()),
        )
        .await
        {
            Ok(Ok(result)) => log_shutdown_result(result),
            Ok(Err(error)) => {
                tracing::warn!("opentelemetry tracer provider shutdown task failed: {error}");
            }
            Err(_) => {
                tracing::warn!(
                    timeout_secs = SHUTDOWN_TIMEOUT.as_secs(),
                    "opentelemetry tracer provider shutdown timed out"
                );
            }
        }
    }

    /// Synchronous fallback for callers outside an async shutdown path.
    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        if let Some(provider) = self.provider.take() {
            log_shutdown_result(provider.shutdown());
        }
    }
}

fn log_shutdown_result(result: OTelSdkResult) {
    if let Err(error) = result
        && !is_already_shutdown(&error)
    {
        tracing::warn!("opentelemetry tracer provider shutdown failed: {error}");
    }
}

fn is_already_shutdown(error: &OTelSdkError) -> bool {
    match error {
        OTelSdkError::AlreadyShutdown => true,
        OTelSdkError::InternalFailure(message) => message.contains("AlreadyShutdown"),
        _ => false,
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

enum InitOutcome {
    EnabledOtlp,
    EnabledConsole,
    Disabled(&'static str),
    Failed(String),
}

/// Initializes structured logging (`RUST_LOG`, defaulting to `info`) and OpenTelemetry tracing.
///
/// Always registers W3C Trace Context and Baggage propagation so incoming `traceparent`/`baggage`
/// headers continue the upstream trace. Attaches an OTLP HTTP/protobuf batch exporter when
/// `OTEL_EXPORTER_OTLP_ENDPOINT` or `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` is configured (unless
/// `OTEL_TRACES_EXPORTER=none`), or a console exporter when `OTEL_TRACES_EXPORTER=console`.
pub fn init_tracing(instrumentation_scope: &'static str) -> TelemetryGuard {
    global::set_text_map_propagator(TextMapCompositePropagator::new(vec![
        Box::new(TraceContextPropagator::new()),
        Box::new(BaggagePropagator::new()),
    ]));

    let (provider, outcome) = build_tracer_provider(instrumentation_scope);
    let max_level = max_export_level();
    let otel_layer = provider.as_ref().map(|provider| {
        global::set_tracer_provider(provider.clone());
        let tracer = provider.tracer(instrumentation_scope);
        tracing_opentelemetry::layer()
            .with_tracer(tracer)
            .with_filter(filter_fn(move |meta| {
                should_export_metadata(meta, max_level)
            }))
    });

    let fmt_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_ansi(std::io::stdout().is_terminal())
        .with_filter(fmt_filter);

    // Per-layer filters keep stdout governed by `RUST_LOG` (e.g. `warn,vtop_verifier=info`) while
    // always exporting spans from our server/client crates (including `vmate_server::http`
    // and `vtop_client::client::transport`) to OpenTelemetry.
    tracing_subscriber::registry()
        .with(fmt_layer)
        .with(otel_layer)
        .init();

    match outcome {
        InitOutcome::EnabledOtlp => {
            tracing::info!(
                scope = instrumentation_scope,
                span_level = %max_level,
                "opentelemetry tracing enabled (otlp)"
            );
        }
        InitOutcome::EnabledConsole => {
            tracing::info!(
                scope = instrumentation_scope,
                span_level = %max_level,
                "opentelemetry tracing enabled (console)"
            );
        }
        InitOutcome::Disabled(reason) => {
            tracing::debug!(
                scope = instrumentation_scope,
                reason,
                "opentelemetry tracing disabled"
            );
        }
        InitOutcome::Failed(reason) => {
            tracing::warn!(
                scope = instrumentation_scope,
                error = %reason,
                "opentelemetry tracing disabled after exporter init failure"
            );
        }
    }

    TelemetryGuard { provider }
}

fn max_export_level() -> tracing::Level {
    match non_empty_env("OTEL_SPAN_LEVEL")
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("error") => tracing::Level::ERROR,
        Some("warn") => tracing::Level::WARN,
        Some("debug") => tracing::Level::DEBUG,
        Some("trace") => tracing::Level::TRACE,
        _ => tracing::Level::INFO,
    }
}

fn should_export_metadata(meta: &tracing::Metadata<'_>, max_level: tracing::Level) -> bool {
    *meta.level() <= max_level && should_export_target(meta.target())
}

/// Allowlists our server/client crates for OpenTelemetry export so exporter internals and noisy
/// dependencies never recurse into OTLP or flood traces. `vtop_engine::access` is kept stdout-only
/// so `otel_middleware` owns the single HTTP `SERVER` span without exporting student `regno`.
fn should_export_target(target: &str) -> bool {
    if target == "vtop_engine::access" || target.starts_with("vtop_engine::access::") {
        return false;
    }
    matches!(
        target.split("::").next(),
        Some(
            "vmate_server"
                | "vtop_engine"
                | "vtop_verifier"
                | "vtop_mcp"
                | "vtop_client"
                | "vtop_proof"
        )
    )
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn has_resource_attr(raw: Option<&str>, key: &str) -> bool {
    raw.is_some_and(|attrs| {
        attrs.split(',').any(|pair| {
            pair.split_once('=')
                .is_some_and(|(k, v)| k.trim() == key && !v.trim().is_empty())
        })
    })
}

fn build_resource(instrumentation_scope: &'static str) -> Resource {
    let raw_attrs = non_empty_env("OTEL_RESOURCE_ATTRIBUTES");
    let mut builder = Resource::builder();
    if non_empty_env("OTEL_SERVICE_NAME").is_none()
        && !has_resource_attr(raw_attrs.as_deref(), "service.name")
    {
        builder = builder.with_service_name(instrumentation_scope);
    }
    if let Some(version) = non_empty_env("OTEL_SERVICE_VERSION")
        && !has_resource_attr(raw_attrs.as_deref(), "service.version")
    {
        builder = builder.with_attribute(KeyValue::new("service.version", version));
    }
    if let Some(env_name) = non_empty_env("RAILWAY_ENVIRONMENT_NAME")
        && !has_resource_attr(raw_attrs.as_deref(), "deployment.environment.name")
    {
        builder = builder.with_attribute(KeyValue::new("deployment.environment.name", env_name));
    }
    if let Some(replica_id) = non_empty_env("RAILWAY_REPLICA_ID")
        && !has_resource_attr(raw_attrs.as_deref(), "service.instance.id")
    {
        builder = builder.with_attribute(KeyValue::new("service.instance.id", replica_id));
    }
    builder.build()
}

fn build_tracer_provider(
    instrumentation_scope: &'static str,
) -> (Option<SdkTracerProvider>, InitOutcome) {
    let traces_exporter = non_empty_env("OTEL_TRACES_EXPORTER");
    if traces_exporter
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("none"))
    {
        return (None, InitOutcome::Disabled("OTEL_TRACES_EXPORTER=none"));
    }

    if traces_exporter
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("console"))
    {
        let provider = SdkTracerProvider::builder()
            .with_resource(build_resource(instrumentation_scope))
            .with_simple_exporter(ConsoleSpanExporter)
            .build();
        return (Some(provider), InitOutcome::EnabledConsole);
    }

    let has_endpoint = non_empty_env("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT").is_some()
        || non_empty_env("OTEL_EXPORTER_OTLP_ENDPOINT").is_some();
    if !has_endpoint {
        return (None, InitOutcome::Disabled("no OTLP endpoint configured"));
    }

    let http_client = match build_otlp_http_client() {
        Ok(client) => client,
        Err(error) => {
            return (
                None,
                InitOutcome::Failed(format!("cannot build OTLP HTTP client: {error}")),
            );
        }
    };

    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return (
            None,
            InitOutcome::Failed(
                "init_tracing must be called inside a Tokio runtime for OTLP".into(),
            ),
        );
    };

    let exporter = match opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_http_client(TokioOtlpClient {
            handle,
            client: http_client,
        })
        .build()
    {
        Ok(exporter) => exporter,
        Err(error) => {
            return (
                None,
                InitOutcome::Failed(format!("cannot build OTLP span exporter: {error}")),
            );
        }
    };

    let provider = SdkTracerProvider::builder()
        .with_resource(build_resource(instrumentation_scope))
        .with_batch_exporter(exporter)
        .build();
    (Some(provider), InitOutcome::EnabledOtlp)
}

/// Builds a `reqwest::Client` using `rustls` with `ring` and bundled `webpki-roots` so OTLP export
/// works over both plain HTTP (Railway host receiver) and HTTPS without system CA certificates.
pub(crate) fn build_otlp_http_client() -> Result<reqwest::Client, reqwest::Error> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let builder = match rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    {
        Ok(tls) => {
            let mut tls = tls.with_root_certificates(roots).with_no_client_auth();
            tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
            reqwest::Client::builder().tls_backend_preconfigured(tls)
        }
        Err(_) => reqwest::Client::builder(),
    };
    builder
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
}

/// Runs async `reqwest::Client` OTLP exports on the caller's Tokio runtime so
/// `opentelemetry_sdk`'s dedicated OS `BatchProcessor` thread never polls Tokio I/O without a
/// reactor, while avoiding `reqwest::blocking::Client`'s drop-in-async-context panic.
#[derive(Debug)]
struct TokioOtlpClient {
    handle: tokio::runtime::Handle,
    client: reqwest::Client,
}

#[async_trait::async_trait]
impl HttpClient for TokioOtlpClient {
    async fn send_bytes(&self, request: Request<Bytes>) -> Result<Response<Bytes>, HttpError> {
        let client = self.client.clone();
        self.handle
            .spawn(async move { client.send_bytes(request).await })
            .await
            .map_err(|error| Box::new(error) as HttpError)?
    }
}

/// Minimal stdout-free console exporter for local `OTEL_TRACES_EXPORTER=console` verification.
#[derive(Debug)]
struct ConsoleSpanExporter;

impl SpanExporter for ConsoleSpanExporter {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        #[expect(
            clippy::print_stderr,
            reason = "OTEL_TRACES_EXPORTER=console prints spans directly without recursing into tracing"
        )]
        for span in batch {
            let attrs: Vec<String> = span
                .attributes
                .iter()
                .map(|kv| format!("{}={}", kv.key, kv.value))
                .collect();
            eprintln!(
                "[otel-span] trace={} span={} parent={} kind={:?} name={:?} status={:?} attrs=[{}]",
                span.span_context.trace_id(),
                span.span_context.span_id(),
                span.parent_span_id,
                span.span_kind,
                span.name,
                span.status,
                attrs.join(", ")
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    #[test]
    fn target_filter_excludes_exporter_internals_and_keeps_app_targets() {
        assert!(!should_export_target("opentelemetry_otlp::exporter"));
        assert!(!should_export_target("hyper_util::client::legacy"));
        assert!(!should_export_target("reqwest::connect"));
        assert!(!should_export_target("h2::codec"));
        assert!(!should_export_target("vtop_engine::access"));
        assert!(should_export_target("vmate_server::http"));
        assert!(should_export_target("vtop_engine::engine"));
        assert!(should_export_target("vtop_verifier::proof"));
        assert!(should_export_target("vtop_mcp::bridge"));
        assert!(should_export_target("vtop_client::client::transport"));
        assert!(should_export_target("vtop_proof::tls12"));
    }

    #[test]
    fn resource_attr_detection_parses_comma_separated_pairs() {
        assert!(has_resource_attr(
            Some("service.name=engine,deployment.environment.name=prod"),
            "service.name"
        ));
        assert!(has_resource_attr(
            Some("service.name = engine "),
            "service.name"
        ));
        assert!(!has_resource_attr(Some("service.name="), "service.name"));
        assert!(!has_resource_attr(None, "service.name"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn batch_otlp_exporter_delivers_spans_from_background_thread() {
        use opentelemetry_otlp::WithExportConfig as _;

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                drop(sock.read(&mut buf).await);
                hits_clone.fetch_add(1, Ordering::SeqCst);
                drop(
                    sock.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await,
                );
            }
        });

        let exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_http()
            .with_endpoint(format!("http://{addr}/v1/traces"))
            .with_http_client(TokioOtlpClient {
                handle: tokio::runtime::Handle::current(),
                client: build_otlp_http_client().unwrap(),
            })
            .build()
            .unwrap();

        let provider = SdkTracerProvider::builder()
            .with_batch_exporter(exporter)
            .build();
        let tracer = provider.tracer("vmate-server-test");
        {
            use opentelemetry::trace::Tracer as _;
            let _span = tracer.start("test-batch-export");
        }
        let guard = TelemetryGuard {
            provider: Some(provider),
        };
        guard.shutdown_async().await;
        server.abort();

        assert!(
            hits.load(Ordering::SeqCst) >= 1,
            "expected at least one OTLP POST from BatchSpanProcessor"
        );
    }
}
