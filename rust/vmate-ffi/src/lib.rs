//! Thin BoltFFI shell over `vmate-core` and `vmate-domain`.

// Deep async boltffi::export futures nest deeper than the default 128 when the
// compiler proves them Send.
#![recursion_limit = "256"]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic
    )
)]

mod account;
mod android_log;
mod host;
mod pages;
mod remote;
mod tools;
#[cfg(target_arch = "wasm32")]
mod web_log;

use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures::FutureExt;

use vmate_domain::dev::PlatformConfig;
use vmate_domain::policy::inspector_runs::{
    FlowDetail, FlowFilter, FlowList, LineSource, LogLevel, Run,
};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::settings_rows::{SettingChange, Settings};
use vmate_domain::shell::OtpEntryView;

pub use host::{
    AppEvents, BiometricProgress, CookiePort, FsEntry, FsPort, LiveListener, NetPort,
    OtpEntryListener, PageListener, SecretPort, ShellListener, SystemPort,
};
pub use pages::{ChangesAction, OutingAction};
pub use remote::{ForwardingAction, KeyAction, ServerAction, VitianAction};
pub use tools::{
    DevAction, DevOutcome, DocAction, DownloadAction, activity_save, attendance_threshold,
    biometric_backoff_secs, default_server, gmail_parse_client, log_event, obs_init,
    otp_clipboard_candidate, otp_code_is_valid, otp_code_max_len, otp_lifetime_secs, pair_code,
    vtop_intermediate_ca,
};

boltffi::scaffolding!();

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic across FFI".to_owned()
    }
}

fn log_async_panic(reason: &str) {
    android_log::ensure_sink();
    let mut fields = HashMap::new();
    fields.insert("reason".to_owned(), reason.to_owned());
    vmate_core::obs::log_event(
        "error".to_owned(),
        "vmate-ffi".to_owned(),
        None,
        "async FFI export panicked".to_owned(),
        fields,
    );
}

pub(crate) async fn catch_async_result_with<T, E, F>(
    fut: F,
    on_panic: impl FnOnce(String) -> E,
) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
{
    match AssertUnwindSafe(fut).catch_unwind().await {
        Ok(result) => result,
        Err(payload) => {
            let reason = panic_message(payload);
            log_async_panic(&reason);
            Err(on_panic(reason))
        }
    }
}

pub(crate) async fn catch_async_result<T, F>(fut: F) -> Result<T, CoreError>
where
    F: Future<Output = Result<T, CoreError>>,
{
    catch_async_result_with(fut, |reason| CoreError::Other { reason }).await
}

pub(crate) async fn catch_async_unit<F>(fut: F)
where
    F: Future<Output = ()>,
{
    if let Err(payload) = AssertUnwindSafe(fut).catch_unwind().await {
        let reason = panic_message(payload);
        log_async_panic(&reason);
    }
}

pub(crate) async fn catch_async_default<T, F>(fut: F) -> T
where
    T: Default,
    F: Future<Output = T>,
{
    match AssertUnwindSafe(fut).catch_unwind().await {
        Ok(value) => value,
        Err(payload) => {
            let reason = panic_message(payload);
            log_async_panic(&reason);
            T::default()
        }
    }
}

pub(crate) async fn catch_async_or<T, F>(fut: F, fallback: impl FnOnce(String) -> T) -> T
where
    F: Future<Output = T>,
{
    match AssertUnwindSafe(fut).catch_unwind().await {
        Ok(value) => value,
        Err(payload) => {
            let reason = panic_message(payload);
            log_async_panic(&reason);
            fallback(reason)
        }
    }
}

#[boltffi::export]
pub struct Core(pub(crate) Arc<vmate_core::Core>);

#[boltffi::export]
pub struct SettingsStore(Arc<vmate_core::SettingsStore>);

#[boltffi::export]
pub struct ShellWatch(Arc<vmate_core::ShellWatch>);

#[boltffi::export]
pub struct PageWatch(Arc<vmate_core::PageWatch>);

#[boltffi::export]
pub struct LiveWatch(pub(crate) Arc<vmate_core::LiveWatch>);

#[boltffi::export]
pub struct LogView(Arc<vmate_core::LogView>);

#[boltffi::export]
pub struct OtpEntry(Arc<vmate_core::OtpEntry>);

#[boltffi::export]
impl Core {
    #[expect(
        clippy::too_many_arguments,
        reason = "flat constructor avoids callback-bearing structs across FFI"
    )]
    pub fn new(
        flow: String,
        data_dir: String,
        cache_dir: String,
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
    ) -> Result<Self, CoreError> {
        debug_assert!(
            !data_dir.is_empty() && !cache_dir.is_empty(),
            "Core::new requires non-empty data_dir and cache_dir"
        );
        android_log::ensure_sink();
        let core = vmate_core::Core::new(
            flow,
            data_dir,
            cache_dir,
            config,
            host::net_port(net),
            host::cookie_port(cookies),
            host::secret_port(secrets),
            host::system_port(system),
        )?;
        Ok(Self(core))
    }

    /// Like [`Core::new`], backed by an in-memory filesystem hydrated from `entries` (without
    /// firing [`FsPort`] callbacks during preload) and mirrored to `fs` on every write/remove.
    #[expect(
        clippy::too_many_arguments,
        reason = "flat constructor avoids callback-bearing structs across FFI"
    )]
    pub fn new_with_fs(
        flow: String,
        data_dir: String,
        cache_dir: String,
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
        fs: Arc<dyn FsPort>,
        entries: Vec<FsEntry>,
    ) -> Result<Self, CoreError> {
        debug_assert!(
            !data_dir.is_empty() && !cache_dir.is_empty(),
            "Core::new_with_fs requires non-empty data_dir and cache_dir"
        );
        android_log::ensure_sink();
        let mem = Arc::new(vmate_core::InMemoryFs::with_persistence(host::fs_port(fs)));
        if !entries.is_empty() {
            mem.preload(
                entries
                    .into_iter()
                    .map(|entry| (entry.path, entry.bytes))
                    .collect(),
            );
        }
        let core = vmate_core::Core::new_with_fs(
            flow,
            data_dir,
            cache_dir,
            config,
            host::net_port(net),
            host::cookie_port(cookies),
            host::secret_port(secrets),
            host::system_port(system),
            mem,
        )?;
        Ok(Self(core))
    }

    pub fn settings_store(&self) -> SettingsStore {
        SettingsStore(self.0.settings_store())
    }

    pub fn set_events(&self, events: Arc<dyn AppEvents>) {
        self.0.set_events(host::app_events(events));
    }

    pub fn app_shown(&self, flow: String, shown: bool) {
        self.0.app_shown(flow, shown);
    }

    pub fn resumes(&self) -> u32 {
        self.0.resumes()
    }

    pub fn watch_shell(&self, listener: Arc<dyn ShellListener>) -> ShellWatch {
        ShellWatch(self.0.watch_shell(host::shell_listener(listener)))
    }

    pub fn page_watch(
        &self,
        flow: String,
        page: PageId,
        item: String,
        listener: Arc<dyn PageListener>,
    ) -> PageWatch {
        PageWatch(
            self.0
                .clone()
                .page_watch(flow, page, item, host::page_listener(listener)),
        )
    }

    pub fn ws_on_open(&self, id: u64) {
        debug_assert!(id > 0, "ws_on_open handle id must be > 0");
        self.0.ws_on_open(id);
    }

    pub fn ws_on_text(&self, id: u64, text: String) {
        debug_assert!(id > 0, "ws_on_text handle id must be > 0");
        self.0.ws_on_text(id, text);
    }

    pub fn ws_on_closed(&self, id: u64, reason: String) {
        debug_assert!(id > 0, "ws_on_closed handle id must be > 0");
        self.0.ws_on_closed(id, reason);
    }

    pub fn trim_memory(&self) {
        self.0.trim_memory();
    }
}

#[boltffi::export]
impl SettingsStore {
    pub fn open(dir: String) -> Self {
        debug_assert!(
            !dir.is_empty(),
            "SettingsStore::open requires non-empty dir"
        );
        Self(vmate_core::SettingsStore::open(dir))
    }

    pub fn read_entries(dir: String, entries: Vec<FsEntry>) -> Settings {
        debug_assert!(
            !dir.is_empty(),
            "SettingsStore::read_entries requires non-empty dir"
        );
        let mem = Arc::new(vmate_core::InMemoryFs::new());
        if !entries.is_empty() {
            mem.preload(
                entries
                    .into_iter()
                    .map(|entry| (entry.path, entry.bytes))
                    .collect(),
            );
        }
        vmate_core::SettingsStore::open_in_memory(dir, mem).get()
    }

    pub fn get(&self) -> Settings {
        self.0.get()
    }

    pub fn set(&self, change: SettingChange) -> Settings {
        self.0.set(change)
    }
}

#[boltffi::export]
impl ShellWatch {
    pub fn stop(&self) {
        self.0.stop();
    }
}

#[boltffi::export]
impl PageWatch {
    pub async fn refresh(
        &self,
        flow: String,
        trigger: String,
        user: bool,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.clone().refresh(flow, trigger, user)).await
    }

    pub fn reload_cache(&self, flow: String) {
        self.0.reload_cache(flow);
    }

    pub fn shown(&self, on: bool) {
        self.0.shown(on);
    }

    pub fn stop(&self) {
        self.0.stop();
    }

    pub fn key(&self) -> String {
        self.0.key()
    }
}

#[boltffi::export]
impl LiveWatch {
    pub fn stop(&self) {
        self.0.stop();
    }
}

#[boltffi::export]
impl LogView {
    pub fn new(cache_dir: String, max: u32) -> Self {
        debug_assert!(
            !cache_dir.is_empty(),
            "LogView::new requires non-empty cache_dir"
        );
        Self(vmate_core::LogView::new(cache_dir, max))
    }

    pub fn poll(&self) -> bool {
        self.0.poll()
    }

    pub fn flows(&self, min: LogLevel, text: String, filter: FlowFilter, since: i64) -> FlowList {
        self.0.flows(min, text, filter, since)
    }

    pub fn flow(
        &self,
        id: String,
        min: LogLevel,
        text: String,
        source: LineSource,
        since: i64,
    ) -> Option<FlowDetail> {
        self.0.flow(id, min, text, source, since)
    }

    pub fn runs(&self, since: i64, otp_pending: bool, older: bool) -> Vec<Run> {
        self.0.runs(since, otp_pending, older)
    }
}

#[boltffi::export]
impl OtpEntry {
    pub fn new(message: String, issued_at: u64, listener: Arc<dyn OtpEntryListener>) -> Self {
        Self(vmate_core::OtpEntry::new(
            message,
            issued_at,
            host::otp_entry_listener(listener),
        ))
    }

    pub fn view(&self) -> OtpEntryView {
        self.0.view()
    }

    pub fn start(&self, core: &Core, flow: String) {
        self.0.clone().start(core.0.clone(), flow);
    }

    pub fn stop(&self) {
        self.0.stop();
    }

    pub async fn submit(&self, core: &Core, flow: String, code: String) -> Result<bool, CoreError> {
        catch_async_result(self.0.submit(core.0.clone(), flow, code)).await
    }

    pub async fn resend(&self, core: &Core, flow: String) -> bool {
        catch_async_default(self.0.resend(core.0.clone(), flow)).await
    }

    pub fn autofill(&self, core: &Core, src: String) {
        self.0.clone().autofill(core.0.clone(), src);
    }

    pub fn reissued(&self, issued_at: u64) {
        self.0.reissued(issued_at);
    }
}
