//! OpenTelemetry trace export integrated with `tracing-subscriber`.
//!
//! Reads standard `OTEL_*` environment variables (`OTEL_EXPORTER_OTLP_ENDPOINT`,
//! `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_PROTOCOL`,
//! `OTEL_EXPORTER_OTLP_HEADERS`, `OTEL_SERVICE_NAME`, `OTEL_SERVICE_VERSION`,
//! `OTEL_TRACES_EXPORTER`) without hardcoding any endpoint, protocol, or header.

use std::fmt;
use std::io::IsTerminal;
use std::sync::Arc;
use std::time::Duration;

use opentelemetry::propagation::TextMapCompositePropagator;
use opentelemetry::trace::{TraceContextExt as _, TracerProvider as _};
use opentelemetry::{Context, KeyValue, global};
use opentelemetry_http::{Bytes, HttpClient, HttpError, Request, Response};
use opentelemetry_otlp::WithHttpConfig as _;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::{OTelSdkError, OTelSdkResult};
use opentelemetry_sdk::propagation::{BaggagePropagator, TraceContextPropagator};
use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanExporter};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_opentelemetry::OpenTelemetrySpanExt as _;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const OTLP_POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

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
    let is_tty = std::io::stdout().is_terminal();
    let fmt_layer = match select_log_format(non_empty_env("LOG_FORMAT").as_deref(), is_tty) {
        LogFormat::Json => tracing_subscriber::fmt::layer()
            .event_format(JsonTraceFormat)
            .with_filter(fmt_filter)
            .boxed(),
        LogFormat::Pretty => tracing_subscriber::fmt::layer()
            .with_ansi(is_tty)
            .with_filter(fmt_filter)
            .boxed(),
    };

    // Per-layer filters keep stdout governed by `RUST_LOG` (e.g. `warn,vtop_verifier=info`) while
    // always exporting spans from our server/client crates (including `vmate_server::http`
    // and `vtop_client::client::transport`) to OpenTelemetry.
    tracing_subscriber::registry()
        .with(otel_layer)
        .with(fmt_layer)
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
        // Railway's host OTLP proxy closes idle sockets around 15s; expire pooled connections
        // slightly earlier to avoid spurious TCP_INVALID_SYN drops on reuse.
        .pool_idle_timeout(OTLP_POOL_IDLE_TIMEOUT)
        .build()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogFormat {
    Json,
    Pretty,
}

fn select_log_format(override_env: Option<&str>, is_tty: bool) -> LogFormat {
    match override_env.map(str::to_ascii_lowercase).as_deref() {
        Some("json") => LogFormat::Json,
        Some("text" | "pretty") => LogFormat::Pretty,
        _ if is_tty => LogFormat::Pretty,
        _ => LogFormat::Json,
    }
}

fn active_trace_ids() -> Option<(String, String)> {
    let span_cx = tracing::Span::current().context();
    let span_ref = span_cx.span();
    let sc = span_ref.span_context();
    if sc.is_valid() {
        return Some((sc.trace_id().to_string(), sc.span_id().to_string()));
    }
    let current_cx = Context::current();
    let current_ref = current_cx.span();
    let sc = current_ref.span_context();
    if sc.is_valid() {
        return Some((sc.trace_id().to_string(), sc.span_id().to_string()));
    }
    None
}

struct JsonFieldVisitor {
    message: Option<String>,
    fields: serde_json::Map<String, serde_json::Value>,
}

impl JsonFieldVisitor {
    fn new() -> Self {
        Self {
            message: None,
            fields: serde_json::Map::new(),
        }
    }

    fn insert(&mut self, name: &str, value: serde_json::Value) {
        if matches!(name, "level" | "target" | "trace_id" | "span_id") {
            return;
        }
        self.fields.insert(name.to_owned(), value);
    }
}

impl Visit for JsonFieldVisitor {
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field.name(), serde_json::Value::Bool(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field.name(), serde_json::Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field.name(), serde_json::Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        if let Some(num) = serde_json::Number::from_f64(value) {
            self.insert(field.name(), serde_json::Value::Number(num));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_owned());
        } else {
            self.insert(field.name(), serde_json::Value::String(value.to_owned()));
        }
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.insert(field.name(), serde_json::Value::String(value.to_string()));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let rendered = format!("{value:?}");
        if field.name() == "message" {
            self.message = Some(rendered);
        } else {
            self.insert(field.name(), serde_json::Value::String(rendered));
        }
    }
}

/// Emits single-line JSON structured logs matching Railway's schema (`message`, `level`,
/// `trace_id`, `span_id`, plus top-level structured attributes) so log lines link to traces.
struct JsonTraceFormat;

impl<S, N> FormatEvent<S, N> for JsonTraceFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let mut visitor = JsonFieldVisitor::new();
        event.record(&mut visitor);

        let level = match *meta.level() {
            tracing::Level::ERROR => "error",
            tracing::Level::WARN => "warn",
            tracing::Level::INFO => "info",
            tracing::Level::DEBUG => "debug",
            tracing::Level::TRACE => "trace",
        };
        let message = visitor.message.unwrap_or_else(|| meta.name().to_owned());

        let mut obj = serde_json::Map::with_capacity(visitor.fields.len() + 5);
        obj.insert("level".into(), serde_json::Value::String(level.into()));
        obj.insert("message".into(), serde_json::Value::String(message));
        obj.insert(
            "target".into(),
            serde_json::Value::String(meta.target().to_owned()),
        );
        if let Some((trace_id, span_id)) = active_trace_ids() {
            obj.insert("trace_id".into(), serde_json::Value::String(trace_id));
            obj.insert("span_id".into(), serde_json::Value::String(span_id));
        }
        obj.extend(visitor.fields);

        let line =
            serde_json::to_string(&serde_json::Value::Object(obj)).map_err(|_| fmt::Error)?;
        writeln!(writer, "{line}")
    }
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

    #[test]
    fn select_log_format_respects_override_and_tty_default() {
        assert_eq!(select_log_format(None, true), LogFormat::Pretty);
        assert_eq!(select_log_format(None, false), LogFormat::Json);
        assert_eq!(select_log_format(Some("json"), true), LogFormat::Json);
        assert_eq!(select_log_format(Some("JSON"), true), LogFormat::Json);
        assert_eq!(select_log_format(Some("text"), false), LogFormat::Pretty);
        assert_eq!(select_log_format(Some("pretty"), false), LogFormat::Pretty);
    }

    #[test]
    fn json_trace_format_includes_trace_and_span_ids_even_inside_filtered_child_span() {
        use std::io;
        use std::sync::Mutex;

        use opentelemetry::trace::{SpanContext, SpanId, TraceFlags, TraceId, TraceState};
        use tracing::subscriber::with_default;

        #[derive(Clone, Default)]
        struct BufWriter(Arc<Mutex<Vec<u8>>>);

        impl io::Write for BufWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let buf = BufWriter::default();
        let make_writer = {
            let buf = buf.clone();
            move || buf.clone()
        };

        let provider = SdkTracerProvider::builder().build();
        let tracer = provider.tracer("vmate-server-test");
        let otel_layer = tracing_opentelemetry::layer()
            .with_tracer(tracer)
            .with_filter(filter_fn(|meta| {
                should_export_metadata(meta, tracing::Level::INFO)
            }));
        let fmt_layer = tracing_subscriber::fmt::layer()
            .event_format(JsonTraceFormat)
            .with_writer(make_writer);
        let subscriber = tracing_subscriber::registry()
            .with(otel_layer)
            .with(fmt_layer);

        let expected_trace_id = TraceId::from_hex("4bf92f3577b34da6a3ce929d0e0e4736").unwrap();
        let parent_span_id = SpanId::from_hex("00f067aa0ba902b7").unwrap();
        let parent_cx = Context::new().with_remote_span_context(SpanContext::new(
            expected_trace_id,
            parent_span_id,
            TraceFlags::SAMPLED,
            true,
            TraceState::default(),
        ));

        with_default(subscriber, || {
            let root = tracing::info_span!(target: "vmate_server::http", "http.server.request");
            root.set_parent(parent_cx).unwrap();
            let _root_guard = root.enter();
            tracing::info!(target: "vtop_verifier::proof", phase = "ticket", ms = 42u64, "proof step");

            let access = tracing::info_span!(target: "vtop_engine::access", "request");
            let _access_guard = access.enter();
            tracing::info!(target: "vtop_engine::access", status = 200u16, "handled");
        });

        let output = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<serde_json::Value> = output
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "expected 2 JSON log lines, got: {output}");

        let first = &lines[0];
        assert_eq!(first["level"], "info");
        assert_eq!(first["message"], "proof step");
        assert_eq!(first["target"], "vtop_verifier::proof");
        assert_eq!(first["phase"], "ticket");
        assert_eq!(first["ms"], 42);
        assert_eq!(first["trace_id"], "4bf92f3577b34da6a3ce929d0e0e4736");
        assert!(first["span_id"].as_str().is_some_and(|s| s.len() == 16));

        let second = &lines[1];
        assert_eq!(second["level"], "info");
        assert_eq!(second["message"], "handled");
        assert_eq!(second["status"], 200);
        assert_eq!(second["trace_id"], "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(second["span_id"], first["span_id"]);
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
