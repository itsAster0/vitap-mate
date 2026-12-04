//! Docs, downloads, mess menu, Gmail, guides, developer tools, now, assistant, sync, activity,
//! store and free-function exports.

use std::collections::HashMap;

use vmate_domain::activity::{SyncKind, SyncOutcome, SyncResult, TrackEnd};
use vmate_domain::dev::CacheScope;
use vmate_domain::foundations::docs::{
    Doc, DocKind, DocReconcile, DocSort, FolderFile, PendingDownload, StoredSavedFile,
};
use vmate_domain::gmail::{GmailAccount, GmailClient, GmailError, GmailOtp};
use vmate_domain::guides::{GuideError, GuidePage, UpdatesGuide};
use vmate_domain::now::{AssistantAsk, Now, NowTab, OutingUpdate};
use vmate_domain::pages::mess_menu::{MessPreview, MessTable, MessToday};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::sync_health::{SyncHealth, SyncResume};

use crate::{
    Core, android_log, catch_async_default, catch_async_or, catch_async_result,
    catch_async_result_with, catch_async_unit,
};

#[boltffi::export]
impl Core {
    // --- Sync, Activity, Freshness & Store ---

    pub fn cancel_fetches(&self, flow: String) {
        self.0.cancel_fetches(flow);
    }

    pub fn track_start(&self, flow: String, label: String) -> u64 {
        self.0.track_start(flow, label)
    }

    pub fn track_end(&self, flow: String, id: u64, how: TrackEnd) {
        self.0.track_end(flow, id, how);
    }

    pub async fn timetable_calendar_if_old(&self, semester: String) -> bool {
        catch_async_default(self.0.clone().timetable_calendar_if_old(semester)).await
    }

    pub async fn timetable_exams_if_exam_today(&self, semester: String) -> bool {
        catch_async_default(self.0.clone().timetable_exams_if_exam_today(semester)).await
    }

    pub async fn sync(
        &self,
        flow: String,
        kind: SyncKind,
        page_timeout_ms: Option<u64>,
    ) -> SyncResult {
        catch_async_or(self.0.clone().sync(flow, kind, page_timeout_ms), |_| {
            SyncResult {
                outcome: SyncOutcome::Failed,
                fetched: 0,
                failed: 0,
            }
        })
        .await
    }

    pub async fn histories_refresh(
        &self,
        flow: String,
        src: String,
        semester: Option<String>,
        keys: Vec<String>,
    ) -> Vec<String> {
        catch_async_default(self.0.clone().histories_refresh(flow, src, semester, keys)).await
    }

    pub fn sync_health(&self) -> SyncHealth {
        self.0.sync_health()
    }

    pub fn set_sync_health(&self, flow: String, health: SyncHealth) -> SyncHealth {
        self.0.set_sync_health(flow, health)
    }

    pub fn sync_health_resume_if(&self, flow: String, cleared: SyncResume) -> SyncHealth {
        self.0.sync_health_resume_if(flow, cleared)
    }

    pub fn enforce_store_cap(&self, flow: String) {
        self.0.enforce_store_cap(flow);
    }

    // --- Now & Assistant ---

    pub fn now(&self, flow: String, at_ms: i64) -> Now {
        self.0.now(flow, at_ms)
    }

    pub fn now_tab(&self, flow: String, at_ms: i64) -> NowTab {
        self.0.now_tab(flow, at_ms)
    }

    pub fn outing_updates(&self, flow: String) -> Vec<OutingUpdate> {
        self.0.outing_updates(flow)
    }

    pub fn assistant(&self, flow: String, ask: AssistantAsk) -> String {
        self.0.assistant(flow, ask)
    }

    // --- Docs, Downloads & Mess Menu ---

    pub fn docs(&self, flow: String) -> Vec<Doc> {
        self.0.docs(flow)
    }

    pub fn docs_sort(&self, flow: String) -> DocSort {
        self.0.docs_sort(flow)
    }

    pub fn docs_sort_set(&self, flow: String, sort: DocSort) {
        self.0.docs_sort_set(flow, sort);
    }

    pub fn docs_query(
        &self,
        flow: String,
        sort: DocSort,
        query: String,
        kind: Option<DocKind>,
    ) -> Vec<Doc> {
        self.0.docs_query(flow, sort, query, kind)
    }

    pub fn doc_add(&self, flow: String, doc: Doc) -> Vec<Doc> {
        self.0.doc_add(flow, doc)
    }

    pub fn doc_rename(&self, flow: String, id: String, name: String) -> Vec<Doc> {
        self.0.doc_rename(flow, id, name)
    }

    pub fn doc_set_mess_menu(&self, flow: String, id: String, on: bool) -> Vec<Doc> {
        self.0.doc_set_mess_menu(flow, id, on)
    }

    pub fn doc_opened(&self, flow: String, id: String, now_ms: i64) -> Vec<Doc> {
        self.0.doc_opened(flow, id, now_ms)
    }

    pub fn doc_save_view(&self, flow: String, id: String, page: i32, zoom: f64) -> Vec<Doc> {
        self.0.doc_save_view(flow, id, page, zoom)
    }

    pub fn doc_remove(&self, flow: String, id: String) -> Option<Doc> {
        self.0.doc_remove(flow, id)
    }

    pub fn docs_active_mess_menu(&self, flow: String) -> Option<Doc> {
        self.0.docs_active_mess_menu(flow)
    }

    pub fn docs_remap(&self, flow: String, moves: HashMap<String, String>) -> Vec<Doc> {
        self.0.docs_remap(flow, moves)
    }

    pub fn docs_replace_all(&self, flow: String, docs: Vec<Doc>) -> Vec<Doc> {
        self.0.docs_replace_all(flow, docs)
    }

    pub fn docs_reconcile(
        &self,
        flow: String,
        files: Vec<FolderFile>,
        now_ms: i64,
    ) -> DocReconcile {
        self.0.docs_reconcile(flow, files, now_ms)
    }

    pub fn docs_download_started(&self, flow: String, id: i64, source: String, name: String) {
        self.0.docs_download_started(flow, id, source, name);
    }

    pub fn docs_download_finished(&self, flow: String, id: i64) {
        self.0.docs_download_finished(flow, id);
    }

    pub fn docs_downloads_pending(
        &self,
        flow: String,
        legacy: HashMap<String, String>,
    ) -> Vec<PendingDownload> {
        self.0.docs_downloads_pending(flow, legacy)
    }

    pub fn downloads_needs_import(&self, flow: String) -> bool {
        self.0.downloads_needs_import(flow)
    }

    pub fn downloads_import(
        &self,
        flow: String,
        files: Vec<StoredSavedFile>,
    ) -> Result<(), CoreError> {
        self.0.downloads_import(flow, files)
    }

    pub fn downloads_saved(&self, flow: String, name: String, uri: String, mime: String) {
        self.0.downloads_saved(flow, name, uri, mime);
    }

    pub fn downloads_moved(&self, flow: String, old_uri: String, new_uri: String) {
        self.0.downloads_moved(flow, old_uri, new_uri);
    }

    pub fn downloads_forget(&self, flow: String, uri: String) {
        self.0.downloads_forget(flow, uri);
    }

    pub fn downloads_saved_list(&self, flow: String) -> Vec<StoredSavedFile> {
        self.0.downloads_saved_list(flow)
    }

    pub fn downloads_saved_by_name(&self, flow: String) -> HashMap<String, String> {
        self.0.downloads_saved_by_name(flow)
    }

    pub fn preview_mess_menu(
        &self,
        flow: String,
        tables: Option<Vec<MessTable>>,
        file_name: String,
        now_ms: i64,
    ) -> MessPreview {
        self.0.preview_mess_menu(flow, tables, file_name, now_ms)
    }

    pub fn mess_menu_use(
        &self,
        flow: String,
        doc_id: String,
        tables: Option<Vec<MessTable>>,
        sheet: Option<String>,
    ) -> Vec<Doc> {
        self.0.mess_menu_use(flow, doc_id, tables, sheet)
    }

    pub fn mess_today(&self, flow: String, at_ms: i64) -> MessToday {
        self.0.mess_today(flow, at_ms)
    }

    pub fn mess_snooze(&self, flow: String, at_ms: i64) {
        self.0.mess_snooze(flow, at_ms);
    }

    // --- Guides ---

    pub fn cached_updates_guide(&self, code: i64) -> Option<UpdatesGuide> {
        self.0.cached_updates_guide(code)
    }

    pub async fn fetch_updates_guide(
        &self,
        flow: String,
        code: i64,
    ) -> Result<UpdatesGuide, GuideError> {
        catch_async_result_with(self.0.fetch_updates_guide(flow, code), |_| {
            GuideError::Unreachable
        })
        .await
    }

    pub fn cached_forwarding_guide(&self, sender: String, step: i32) -> Option<Vec<GuidePage>> {
        self.0.cached_forwarding_guide(sender, step)
    }

    pub async fn fetch_forwarding_guide(
        &self,
        flow: String,
        sender: String,
        step: i32,
    ) -> Result<Vec<GuidePage>, GuideError> {
        catch_async_result_with(self.0.fetch_forwarding_guide(flow, sender, step), |_| {
            GuideError::Unreachable
        })
        .await
    }

    pub fn cached_guide_image(&self, path: String) -> Option<String> {
        self.0.cached_guide_image(path)
    }

    pub async fn fetch_guide_image(
        &self,
        flow: String,
        path: String,
    ) -> Result<String, GuideError> {
        catch_async_result_with(self.0.fetch_guide_image(flow, path), |_| {
            GuideError::Unreachable
        })
        .await
    }

    // --- Gmail ---

    pub fn gmail_account(&self, flow: String) -> Option<GmailAccount> {
        self.0.gmail_account(flow)
    }

    pub async fn gmail_connect(
        &self,
        flow: String,
        client: GmailClient,
        regno: String,
    ) -> Result<GmailAccount, GmailError> {
        catch_async_result_with(self.0.gmail_connect(flow, client, regno), |reason| {
            GmailError::BadState { reason }
        })
        .await
    }

    pub async fn gmail_disconnect(&self, flow: String) {
        catch_async_unit(self.0.gmail_disconnect(flow)).await;
    }

    pub async fn gmail_set_delete_after_reading(
        &self,
        flow: String,
        on: bool,
    ) -> Option<GmailAccount> {
        catch_async_default(self.0.gmail_set_delete_after_reading(flow, on)).await
    }

    pub async fn gmail_find_otp(
        &self,
        flow: String,
        since_ms: i64,
        tried: Vec<String>,
    ) -> Result<Option<GmailOtp>, GmailError> {
        catch_async_result_with(self.0.gmail_find_otp(flow, since_ms, tried), |reason| {
            GmailError::BadState { reason }
        })
        .await
    }

    pub async fn gmail_tidy_up(&self, flow: String, otp: GmailOtp) {
        catch_async_unit(self.0.gmail_tidy_up(flow, otp)).await;
    }

    // --- Developer Tools ---

    pub async fn dev_clear_session(&self, flow: String) -> Result<(), CoreError> {
        catch_async_result(self.0.dev_clear_session(flow)).await
    }

    pub async fn dev_set_account(
        &self,
        flow: String,
        username: String,
        password: String,
    ) -> Result<(), CoreError> {
        catch_async_result(self.0.dev_set_account(flow, username, password)).await
    }

    pub fn dev_clear_cache(&self, flow: String, scope: CacheScope) -> Result<(), CoreError> {
        self.0.dev_clear_cache(flow, scope)
    }

    pub fn dev_reset_semester(&self, flow: String) -> Result<(), CoreError> {
        self.0.dev_reset_semester(flow)
    }

    pub fn dev_clear_attendance(&self, flow: String) -> Result<bool, CoreError> {
        self.0.dev_clear_attendance(flow)
    }

    pub fn dev_drop_latest_history(&self, flow: String) -> Result<u32, CoreError> {
        self.0.dev_drop_latest_history(flow)
    }

    pub fn dev_simulate_changes(&self, flow: String) -> Result<u32, CoreError> {
        self.0.dev_simulate_changes(flow)
    }

    pub async fn dev_cookie_editor_json(&self, flow: String) -> Result<Option<String>, CoreError> {
        catch_async_result(self.0.dev_cookie_editor_json(flow)).await
    }

    pub fn dev_forwarding_server(&self, flow: String) -> String {
        self.0.dev_forwarding_server(flow)
    }

    pub fn dev_set_forwarding_server(
        &self,
        flow: String,
        url: Option<String>,
    ) -> Result<(), CoreError> {
        self.0.dev_set_forwarding_server(flow, url)
    }
}

// --- Exported free functions ---

#[boltffi::export]
pub fn obs_init(data_dir: String) {
    vmate_core::obs::init(data_dir, android_log::platform_sink());
}

#[boltffi::export]
pub fn log_event(
    level: String,
    src: String,
    flow: Option<String>,
    msg: String,
    fields: HashMap<String, String>,
) {
    vmate_core::obs::set_sink(android_log::platform_sink());
    vmate_core::log_event(level, src, flow, msg, fields);
}

#[boltffi::export]
pub fn activity_save(cache_dir: String, since: i64) {
    vmate_core::activity_save(cache_dir, since);
}

#[boltffi::export]
pub fn gmail_parse_client(bytes: Vec<u8>) -> Result<GmailClient, GmailError> {
    vmate_core::gmail_parse_client(bytes)
}

#[boltffi::export]
pub fn gmail_otp(message_json: String, since: i64) -> Option<String> {
    vmate_core::gmail_otp(message_json, since)
}

#[boltffi::export]
pub fn otp_lifetime_secs() -> u32 {
    vmate_core::otp_lifetime_secs()
}

#[boltffi::export]
pub fn biometric_backoff_secs() -> u64 {
    vmate_core::biometric_backoff_secs()
}

#[boltffi::export]
pub fn default_server() -> String {
    vmate_core::default_server()
}

#[boltffi::export]
pub fn pair_code(text: String) -> Option<String> {
    vmate_core::pair_code(text)
}

#[boltffi::export]
pub fn batched_pages() -> Vec<String> {
    vmate_core::batched_pages()
}

#[boltffi::export]
pub fn vtop_intermediate_ca() -> String {
    vmate_core::vtop_intermediate_ca()
}
