//! The app's one OS-neutral log pipeline, for Rust and host shells alike: JSON lines in
//! `<dir>/logs/app.jsonl` (the app passes its cache folder; fields `t l src msg flow regno`, plus
//! span fields and `ms` on span close; rolled to `.1` past [`MAX_BYTES`]), forwarded to the
//! platform [`LogSink`] (registered by the shell via [`init`] or [`set_sink`]; no-op by default).
//! `vtop-client`'s `log` records are bridged in. Lines before [`init`]/[`obs_init`] reach the
//! platform sink only.

use std::collections::HashMap;
#[cfg(any(test, target_arch = "wasm32"))]
use std::collections::VecDeque;
use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::{self, File, OpenOptions};
use std::hash::BuildHasher;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Subscriber};
use tracing_log::NormalizeEvent;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;

use crate::runtime::Stopwatch;

const MAX_BYTES: u64 = 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const LOG_FILE: &str = "app.jsonl";

fn wall_now_ms() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[expect(
            clippy::disallowed_methods,
            reason = "log line timestamp uses wall clock"
        )]
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64)
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
}

fn wall_entropy() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[expect(
            clippy::disallowed_methods,
            reason = "flow ID entropy uses wall clock, never domain time"
        )]
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos() as u64)
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now().to_bits()
    }
}

/// Platform-specific log and span-trace output (registered by the platform shell; no-op by default).
pub trait LogSink: Send + Sync {
    fn log(&self, level: &str, line: &str);
    fn trace_begin(&self, name: &str);
    fn trace_end(&self);
}

/// No-op [`LogSink`] for platforms without a native log/trace backend.
pub struct NoopSink;

impl LogSink for NoopSink {
    fn log(&self, _level: &str, _line: &str) {}
    fn trace_begin(&self, _name: &str) {}
    fn trace_end(&self) {}
}

struct DynamicSink;

impl LogSink for DynamicSink {
    fn log(&self, level: &str, line: &str) {
        platform_sink().log(level, line);
    }

    fn trace_begin(&self, name: &str) {
        platform_sink().trace_begin(name);
    }

    fn trace_end(&self) {
        platform_sink().trace_end();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn logs_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("logs")
}

/// Bounded in-memory JSONL ring buffer used on `wasm32` where disk file logging is unavailable.
#[cfg(any(test, target_arch = "wasm32"))]
struct RingLog {
    lines: VecDeque<Vec<u8>>,
    total_bytes: usize,
    seq: u64,
    cap: usize,
}

#[cfg(any(test, target_arch = "wasm32"))]
impl RingLog {
    const fn new(cap: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            total_bytes: 0,
            seq: 0,
            cap,
        }
    }

    fn push(&mut self, line: Vec<u8>) {
        if line.len() > self.cap {
            return;
        }
        while self.total_bytes.saturating_add(line.len()) > self.cap {
            let Some(dropped) = self.lines.pop_front() else {
                self.total_bytes = 0;
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(dropped.len());
        }
        self.total_bytes = self.total_bytes.saturating_add(line.len());
        self.lines.push_back(line);
        self.seq = self.seq.saturating_add(1);
    }

    fn trim_to(&mut self, target_bytes: usize) {
        while self.total_bytes > target_bytes {
            let Some(dropped) = self.lines.pop_front() else {
                self.total_bytes = 0;
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(dropped.len());
        }
    }

    fn recent(&self, max_bytes: usize) -> Option<String> {
        if max_bytes == 0 || self.lines.is_empty() {
            return None;
        }
        let mut kept: Vec<&[u8]> = Vec::new();
        let mut used = 0_usize;
        for line in self.lines.iter().rev() {
            if used.saturating_add(line.len()) > max_bytes {
                break;
            }
            used = used.saturating_add(line.len());
            kept.push(line.as_slice());
        }
        if kept.is_empty() {
            return None;
        }
        kept.reverse();
        let mut bytes = Vec::with_capacity(used);
        for line in kept {
            bytes.extend_from_slice(line);
        }
        let text = String::from_utf8_lossy(&bytes);
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    fn snapshot_if_changed(&self, seen_seq: u64) -> Option<(u64, Vec<Vec<u8>>)> {
        (self.seq != seen_seq).then(|| (self.seq, self.lines.iter().cloned().collect()))
    }
}

/// The log files' size together, for the storage cap.
pub(crate) fn logs_bytes(cache_dir: &Path) -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        fs::read_dir(logs_dir(cache_dir)).map_or(0, |entries| {
            entries
                .filter_map(|entry| entry.ok()?.metadata().ok())
                .map(|meta| meta.len())
                .sum()
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = cache_dir;
        locked(&RING).total_bytes as u64
    }
}

/// Drops the rolled log whole: the current one stays near [`MAX_BYTES`], so the older is what
/// can go.
pub(crate) fn drop_rolled_log(cache_dir: &Path) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let rolled = logs_dir(cache_dir).join(LOG_FILE).with_extension("jsonl.1");
        if let Err(error) = fs::remove_file(rolled)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(src = "store", %error, "rolled log not removed");
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = cache_dir;
        locked(&RING).trim_to((MAX_BYTES / 2) as usize);
    }
}

/// Reads the trailing `max_bytes` of `<path>`, returning `(bytes, truncated_from_start)`.
#[cfg(not(target_arch = "wasm32"))]
fn read_tail_bytes(path: &Path, max_bytes: usize) -> Option<(Vec<u8>, bool)> {
    if max_bytes == 0 {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let cap = max_bytes as u64;
    let truncated = len > cap;
    let to_read = if truncated {
        file.seek(SeekFrom::End(-(cap as i64))).ok()?;
        max_bytes
    } else {
        usize::try_from(len).ok()?
    };
    let mut buf = Vec::with_capacity(to_read);
    file.take(to_read as u64).read_to_end(&mut buf).ok()?;
    Some((buf, truncated))
}

/// Returns up to `max_bytes` of recent UTF-8 JSONL lines from `<cache_dir>/logs/app.jsonl`
/// (falling back to the tail of `app.jsonl.1` when the current file is smaller than `max_bytes`),
/// or from the in-memory ring buffer on `wasm32`. Already redacted at write time; never returns
/// a partial first line when truncated.
pub(crate) fn read_recent_logs(cache_dir: &Path, max_bytes: usize) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = cache_dir;
        return locked(&RING).recent(max_bytes);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if max_bytes == 0 {
            return None;
        }
        let dir = logs_dir(cache_dir);
        let current_path = dir.join(LOG_FILE);
        let rolled_path = current_path.with_extension("jsonl.1");
        let (mut bytes, mut truncated) = match read_tail_bytes(&current_path, max_bytes) {
            Some(pair) => pair,
            None => read_tail_bytes(&rolled_path, max_bytes)?,
        };
        if !truncated && bytes.len() < max_bytes {
            let remaining = max_bytes.saturating_sub(bytes.len());
            if let Some((mut older, older_truncated)) = read_tail_bytes(&rolled_path, remaining) {
                if !older.ends_with(b"\n") && !bytes.is_empty() {
                    older.push(b'\n');
                }
                older.extend_from_slice(&bytes);
                bytes = older;
                truncated = older_truncated;
            }
        }
        let mut start = 0usize;
        while matches!(bytes.get(start), Some(&b) if (b & 0xC0) == 0x80) {
            start = start.saturating_add(1);
        }
        let slice = bytes.get(start..)?;
        let lossy = String::from_utf8_lossy(slice);
        let aligned = if truncated {
            lossy
                .split_once('\n')
                .map_or(lossy.as_ref(), |(_, rest)| rest)
        } else {
            lossy.as_ref()
        };
        let trimmed = aligned.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    }
}

/// Snapshot of in-memory ring lines on `wasm32` when newer lines have arrived since `seen_seq`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn ring_snapshot_if_changed(seen_seq: u64) -> Option<(u64, Vec<Vec<u8>>)> {
    locked(&RING).snapshot_if_changed(seen_seq)
}

/// Mints an 8-character lowercase hex flow ID matching Kotlin's `Flow.kt` format.
pub(crate) fn mint_flow_id(name: &str) -> String {
    #[cfg(test)]
    if let Some(id) = test_seeded_flow_id(name) {
        return id;
    }
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = wall_entropy();
    let hash = RandomState::new().hash_one((name, seq, nanos));
    let id = ((hash ^ (hash >> 32)) as u32) ^ (seq as u32);
    format!("{id:08x}")
}

#[cfg(test)]
thread_local! {
    /// Per-thread deterministic `(seed, next_seq)` override for [`mint_flow_id`] in simulation
    /// tests, so parallel tests never share flow-ID counter state.
    static TEST_FLOW_SEED: std::cell::RefCell<Option<(u64, u64)>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn test_seeded_flow_id(name: &str) -> Option<String> {
    TEST_FLOW_SEED.with(|cell| {
        let mut slot = cell.borrow_mut();
        let (seed, seq) = slot.as_mut()?;
        *seq = seq.saturating_add(1);
        // Deterministic FNV-1a + SplitMix64 avalanche over (seed, seq, name).
        let mut h = *seed ^ (*seq).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for &byte in name.as_bytes() {
            h ^= u64::from(byte);
            h = h.wrapping_mul(0x1000_0000_01B3);
        }
        h ^= h >> 30;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        let id = ((h ^ (h >> 32)) as u32) ^ (*seq as u32);
        Some(format!("{id:08x}"))
    })
}

/// Runs `work` with [`mint_flow_id`] producing a deterministic 8-hex-char sequence seeded by
/// `seed` on the current thread, restoring the previous state on exit or panic.
#[cfg(test)]
pub(crate) fn with_seeded_flow_ids<T>(seed: u64, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<(u64, u64)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_FLOW_SEED.with(|cell| {
                *cell.borrow_mut() = self.0;
            });
        }
    }
    let prev = TEST_FLOW_SEED.with(|cell| cell.borrow_mut().replace((seed, 0)));
    let _restore = Restore(prev);
    work()
}

#[cfg(not(target_arch = "wasm32"))]
struct LogFile {
    path: PathBuf,
    file: File,
    bytes_written: u64,
}

#[cfg(not(target_arch = "wasm32"))]
static LOG: Mutex<Option<LogFile>> = Mutex::new(None);
#[cfg(target_arch = "wasm32")]
static RING: Mutex<RingLog> = Mutex::new(RingLog::new(MAX_BYTES as usize));
static REGNO: Mutex<Option<String>> = Mutex::new(None);
static SINK: OnceLock<Arc<dyn LogSink>> = OnceLock::new();
static NOOP_SINK: NoopSink = NoopSink;

fn platform_sink() -> &'static dyn LogSink {
    SINK.get().map_or(&NOOP_SINK, Arc::as_ref)
}

/// Registers the platform log and trace sink. Only the first registration takes effect.
pub fn set_sink(sink: Arc<dyn LogSink>) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a second sink registration keeps the first"
    )]
    let _ = SINK.set(sink);
}

/// Starts the pipeline with `sink`, writing to `data_dir/logs/app.jsonl`. Safe to call more than
/// once.
pub fn init(data_dir: String, sink: Arc<dyn LogSink>) {
    set_sink(sink);
    obs_init(data_dir);
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means another write panicked; keep logging.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the pipeline, writing to `data_dir/logs/app.jsonl` (the app passes its cache folder).
/// Safe to call more than once.
pub fn obs_init(data_dir: String) {
    static SUBSCRIBER: Once = Once::new();
    SUBSCRIBER.call_once(|| {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a second init keeps the first subscriber"
        )]
        let _ = tracing_subscriber::registry()
            .with(tracing_subscriber::filter::LevelFilter::INFO)
            .with(Pipeline::new(Arc::new(DynamicSink)))
            .try_init();
        // The release build unwinds, so the FFI boundary hands the host an exception for the one
        // call; this keeps the message and file:line in app.jsonl while chaining the previous hook
        // so test runners still capture and display panic output.
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            tracing::error!(target: "panic", "{info}");
            previous(info);
        }));
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = data_dir;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut log = locked(&LOG);
        if log.is_some() {
            return;
        }
        let path = logs_dir(Path::new(&data_dir)).join(LOG_FILE);
        let opened = fs::create_dir_all(path.parent().unwrap_or(&path))
            .and_then(|()| OpenOptions::new().create(true).append(true).open(&path));
        match opened {
            Ok(file) => {
                let bytes_written = file.metadata().map_or(0, |meta| meta.len());
                *log = Some(LogFile {
                    path,
                    file,
                    bytes_written,
                });
            }
            Err(error) => {
                platform_sink().log("error", &format!("obs log file not opened: {error}"));
            }
        }
    }
}

/// Writes one line from the host shell into the same file and platform sink, in order.
pub fn log_event(
    level: String,
    src: String,
    flow: Option<String>,
    msg: String,
    fields: HashMap<String, String>,
) {
    emit(
        platform_sink(),
        &level,
        &src,
        &msg,
        kotlin_fields(flow, fields),
    );
}

/// A Kotlin line's fields: all text, so redacted by name as `tracing`'s text fields are.
fn kotlin_fields(flow: Option<String>, fields: HashMap<String, String>) -> Map<String, Value> {
    let mut extra: Map<String, Value> = flow
        .map(|flow| ("flow".to_string(), flow.into()))
        .into_iter()
        .collect();
    extra.extend(fields.into_iter().map(|(key, value)| {
        let value = if secret_name(&key) {
            REDACTED.into()
        } else {
            value.into()
        };
        (key, value)
    }));
    extra
}

/// The signed-in student's registration number, used as fallback when no span records `regno`.
pub(crate) fn set_regno(regno: Option<String>) {
    *locked(&REGNO) = regno;
}

fn format_line(
    level: &str,
    src: &str,
    msg: &str,
    fields: Map<String, Value>,
) -> (String, Map<String, Value>) {
    let millis = wall_now_ms();
    let mut line = Map::new();
    line.insert("t".into(), millis.into());
    line.insert("l".into(), level.into());
    line.insert("src".into(), src.into());
    line.insert("msg".into(), msg.into());
    // Per-instance `regno` carried via span/event fields takes precedence over global `REGNO`.
    if !fields.contains_key("regno") {
        let regno = locked(&REGNO).clone();
        if let Some(regno) = regno {
            line.insert("regno".into(), regno.into());
        }
    }
    let mut sink_text = String::with_capacity(
        src.len()
            .saturating_add(msg.len())
            .saturating_add(fields.len().saturating_mul(16))
            .saturating_add(2),
    );
    sink_text.push_str(src);
    sink_text.push(' ');
    sink_text.push_str(msg);
    for (key, value) in &fields {
        sink_text.push(' ');
        sink_text.push_str(key);
        sink_text.push('=');
        match value.as_str() {
            Some(text) => sink_text.push_str(text),
            None => {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "writing to a String is infallible"
                )]
                let _ = write!(sink_text, "{value}");
            }
        }
    }
    line.extend(fields);
    (sink_text, line)
}

fn emit(sink: &dyn LogSink, level: &str, src: &str, msg: &str, fields: Map<String, Value>) {
    let (sink_text, line) = format_line(level, src, msg, fields);
    sink.log(level, &sink_text);
    let Ok(mut encoded) = serde_json::to_vec(&Value::Object(line)) else {
        return;
    };
    encoded.push(b'\n');
    #[cfg(target_arch = "wasm32")]
    {
        locked(&RING).push(encoded);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut guard = locked(&LOG);
        let Some(log) = guard.as_mut() else { return };
        // Logging never breaks the app: a full disk only loses lines.
        if log.bytes_written > MAX_BYTES {
            let rolled = log.path.with_extension("jsonl.1");
            let rotated = match fs::rename(&log.path, &rolled) {
                Ok(()) => true,
                // If `app.jsonl` (or its directory) was deleted externally, recreate it cleanly
                // instead of failing rotation on every write forever.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    if let Some(parent) = log.path.parent() {
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "a failed mkdir shows up on File::create below"
                        )]
                        let _ = fs::create_dir_all(parent);
                    }
                    true
                }
                Err(_) => false,
            };
            if rotated {
                match File::create(&log.path) {
                    Ok(file) => {
                        log.file = file;
                        log.bytes_written = 0;
                    }
                    Err(_) => {
                        // Opening the replacement failed; try reopening or close so we don't keep
                        // writing past the cap into the rolled file.
                        if let Ok(file) =
                            OpenOptions::new().create(true).append(true).open(&log.path)
                        {
                            log.bytes_written = file.metadata().map_or(0, |meta| meta.len());
                            log.file = file;
                        } else {
                            *guard = None;
                            return;
                        }
                    }
                }
            }
        }
        if log.file.write_all(&encoded).is_ok() {
            log.bytes_written = log.bytes_written.saturating_add(encoded.len() as u64);
        }
    }
}

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

fn into_plain(value: Value) -> String {
    match value {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

/// Fields and start time of an open span.
struct SpanData {
    fields: Map<String, Value>,
    started: Stopwatch,
}

/// Field name parts whose text values never reach a log line.
const SECRET_PARTS: [&str; 12] = [
    "cookie", "password", "otp", "csrf", "token", "key", "secret", "sealed", "session", "encdata",
    "userenc", "mpin",
];

/// Parts that make a `..._code` name an ordinary code (`status_code`, `error_code`).
const PLAIN_CODES: [&str; 3] = ["status", "error", "http"];

const REDACTED: &str = "[redacted]";

/// Whether a field named `name` may hold a secret. It goes by the name's `_`, `.` and `-`
/// parts in any case (plural `s` dropped), so `flow`, `status` or `keyword` stay; a lone `code` is an edge or
/// HTTP error code, while `pair_code` or `otp_code` is a secret. Numbers and bools are never
/// redacted (counts, lengths, times and flags), only text.
fn secret_name(name: &str) -> bool {
    let mut count = 0_usize;
    let mut has_code = false;
    let mut has_plain = false;
    for part in name.split(['_', '.', '-']) {
        count = count.saturating_add(1);
        let base = part.strip_suffix(['s', 'S']).unwrap_or(part);
        let is = |word: &&str| part.eq_ignore_ascii_case(word) || base.eq_ignore_ascii_case(word);
        if SECRET_PARTS.iter().any(is) {
            return true;
        }
        if is(&"code") {
            has_code = true;
        }
        if PLAIN_CODES.iter().any(is) {
            has_plain = true;
        }
    }
    count > 1 && has_code && !has_plain
}

struct Fields<'a>(&'a mut Map<String, Value>);

impl Visit for Fields<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.insert_text(field, &format!("{value:?}"));
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert_text(field, value);
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, value.into());
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value.into());
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, value.into());
    }
}

impl Fields<'_> {
    /// A text value, unless its name says it may be a secret.
    fn insert_text(&mut self, field: &Field, value: &str) {
        let value = if secret_name(field.name()) {
            REDACTED
        } else {
            value
        };
        self.insert(field, value.into());
    }

    fn insert(&mut self, field: &Field, value: Value) {
        // tracing-log's own fields (log.target, log.file, ...).
        if !field.name().starts_with("log.") {
            self.0.insert(field.name().to_string(), value);
        }
    }
}

fn level_name(level: &Level) -> &'static str {
    match *level {
        Level::TRACE => "trace",
        Level::DEBUG => "debug",
        Level::INFO => "info",
        Level::WARN => "warn",
        Level::ERROR => "error",
    }
}

/// Builds every line from `tracing` events and span closes and forwards to a [`LogSink`].
struct Pipeline {
    sink: Arc<dyn LogSink>,
}

impl Pipeline {
    fn new(sink: Arc<dyn LogSink>) -> Self {
        Self { sink }
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Pipeline {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut fields = Map::new();
        attrs.record(&mut Fields(&mut fields));
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanData {
                fields,
                started: Stopwatch::start(),
            });
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        if let Some(data) = span.extensions_mut().get_mut::<SpanData>() {
            values.record(&mut Fields(&mut data.fields));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let normalized = event.normalized_metadata();
        let meta = normalized.as_ref().unwrap_or_else(|| event.metadata());
        let mut line = Map::new();
        for span in ctx
            .event_scope(event)
            .into_iter()
            .flat_map(|scope| scope.from_root())
        {
            if let Some(data) = span.extensions().get::<SpanData>() {
                for (key, value) in &data.fields {
                    // A span's outcome/error belong to its close line only.
                    if key != "outcome" && key != "error" {
                        line.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        let span_src = line.remove("src");
        let mut fields = Map::new();
        event.record(&mut Fields(&mut fields));
        let msg = fields.remove("message").map_or_default(into_plain);
        // Our own events take the call's src; vtop-client's keep their target.
        let src = match (fields.remove("src"), span_src) {
            (Some(src), _) => into_plain(src),
            (None, Some(src))
                if meta.target().starts_with("vmate_core")
                    || meta.target().starts_with("vmate_ffi") =>
            {
                into_plain(src)
            }
            _ => meta.target().to_string(),
        };
        line.extend(fields);
        emit(
            self.sink.as_ref(),
            level_name(meta.level()),
            &src,
            &msg,
            line,
        );
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else { return };
        let Some(SpanData {
            mut fields,
            started,
        }) = span.extensions_mut().remove::<SpanData>()
        else {
            return;
        };
        if !fields.contains_key("regno")
            && let Some(regno) = span
                .parent()
                .into_iter()
                .flat_map(|parent| parent.scope())
                .find_map(|ancestor| {
                    ancestor
                        .extensions()
                        .get::<SpanData>()
                        .and_then(|data| data.fields.get("regno").cloned())
                })
        {
            fields.insert("regno".into(), regno);
        }
        let src = fields
            .remove("src")
            .map_or_else(|| span.name().to_string(), into_plain);
        let failed = fields.get("outcome").is_some_and(|outcome| outcome != "ok");
        fields.insert("ms".into(), started.elapsed_ms().into());
        emit(
            self.sink.as_ref(),
            if failed { "warn" } else { "info" },
            &src,
            "done",
            fields,
        );
    }

    fn on_enter(&self, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let ext = span.extensions();
        match ext
            .get::<SpanData>()
            .and_then(|data| data.fields.get("src"))
        {
            Some(Value::String(name)) if !name.is_empty() => self.sink.trace_begin(name),
            Some(Value::String(_)) | None => self.sink.trace_begin(span.name()),
            Some(other) => self.sink.trace_begin(&plain(other)),
        }
    }

    fn on_exit(&self, _id: &Id, _ctx: Context<'_, S>) {
        self.sink.trace_end();
    }
}

#[cfg(test)]
mod tests;
