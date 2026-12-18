//! Pure domain model and evaluator for no-auth remote client config: notices, parser
//! kill-switches, and version policy.
//!
//! Wire payloads arrive from Convex `config:status` or `GET /v1/config`. Unknown schema versions
//! fail open (`WireClientConfig::parse_value` returns `None`) so older builds keep working safely.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use vtop_proto::dates;

use crate::pack_state::{PackAdvertisement, PackChannel, kill_switch_blocked};

/// Supported wire schema version for `config:status` and `GET /v1/config`.
pub const CLIENT_CONFIG_SCHEMA: i64 = 1;

/// Default Play Store listing URL used when no valid HTTPS `playUrl` is supplied.
pub const DEFAULT_PLAY_URL: &str =
    "https://play.google.com/store/apps/details?id=com.vitap_pal.app";

/// Default GitHub releases URL used when no valid HTTPS `sideloadUrl` is supplied.
pub const DEFAULT_SIDELOAD_URL: &str = "https://github.com/itsAster0/vitap-mate/releases/latest";

/// Canonical kill-switch scope that pauses all VTOP login, read, write, and background sync flows.
pub const SCOPE_VTOP_ALL: &str = "vtop_all";

/// Canonical kill-switch scope that pauses VTOP sign-in.
pub const SCOPE_VTOP_LOGIN: &str = "vtop_login";

/// Canonical kill-switch scope that pauses VTOP write mutations (such as outing submissions).
pub const SCOPE_VTOP_WRITES: &str = "vtop_writes";

/// Canonical kill-switch scope that pauses scheduled/background VTOP sync.
pub const SCOPE_BACKGROUND_SYNC: &str = "background_sync";

/// Canonical kill-switch scope that pauses the secondary VITian backup source.
/// Intentionally independent of [`SCOPE_VTOP_ALL`] so VITian backup can remain active during a
/// VTOP outage.
pub const SCOPE_VITIAN_BACKUP: &str = "vitian_backup";

/// Builds the canonical kill-switch scope for a VTOP page spec (`page:<spec_name>`).
pub fn page_scope(spec_name: &str) -> String {
    format!("page:{spec_name}")
}

/// How this app build was installed, used for update links and notice targeting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum InstallChannel {
    Play,
    #[default]
    Sideload,
    Debug,
}

impl InstallChannel {
    const fn default_update_url(self) -> &'static str {
        match self {
            Self::Play => DEFAULT_PLAY_URL,
            Self::Sideload | Self::Debug => DEFAULT_SIDELOAD_URL,
        }
    }
}

/// Visual severity of a student-facing remote notice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum NoticeSeverity {
    #[default]
    Info,
    Warning,
    Danger,
}

impl NoticeSeverity {
    const fn rank(self) -> u8 {
        match self {
            Self::Info => 0,
            Self::Warning => 1,
            Self::Danger => 2,
        }
    }
}

/// The single student-facing resolution action for a paused scope or remote notice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum StatusFixAction {
    /// Updating the app fixes the issue (set only when `below_build` / `fix_build` applies).
    Update { url: String, label: String },
    /// An explicit external link attached to a notice (not an app update).
    Link { label: String, url: String },
    /// Maintenance or informational: nothing to install, wait or check again.
    Wait,
}

/// An evaluated student-facing remote notice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ClientNotice {
    pub id: String,
    pub revision: u32,
    pub severity: NoticeSeverity,
    pub title: String,
    pub short_message: String,
    pub body: String,
    pub below_build: Option<u64>,
    pub dismissible: bool,
    pub action_label: Option<String>,
    pub action_url: Option<String>,
    pub affected_scopes: Vec<String>,
    /// Student-facing labels for scopes tied specifically to this notice (never unrelated pauses).
    pub affected_scope_labels: Vec<String>,
    pub updated_at: u64,
    pub expires_at: Option<u64>,
    /// Short ETA suitable for a single-line status strip (only when expiry is within 48 hours).
    pub eta_short: Option<String>,
    /// Detailed ETA suitable for the status sheet header card.
    pub eta_detail: Option<String>,
    pub fix_action: StatusFixAction,
    /// True when this notice affects VTOP flows and "Open VTOP in browser" is relevant.
    pub is_vtop_scope: bool,
}

/// An active evaluated kill-switch pausing a scope on this build.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PausedScope {
    pub scope: String,
    /// Student-facing label for this scope (e.g. "Attendance", "Sign-in").
    pub label: String,
    pub title: String,
    pub message: String,
    pub notice_id: Option<String>,
    pub fix_build: Option<u64>,
    pub update_url: Option<String>,
    pub expires_at: Option<u64>,
    /// Short ETA for strips (e.g. `"Back ~6:30 PM"`), present when `expires_at` is within 48h.
    pub eta_short: Option<String>,
    /// Detailed ETA for sheets/gates (e.g. `"Expected back around 6:30 PM"`).
    pub eta_detail: Option<String>,
    pub fix_action: StatusFixAction,
    /// True when this pause covers VTOP (not `vitian_backup`).
    pub is_vtop_scope: bool,
}

/// Evaluated app version policy for this build and install channel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ClientUpdateInfo {
    pub force_update: bool,
    pub update_available: bool,
    pub min_build: Option<u64>,
    pub latest_build: Option<u64>,
    pub latest_version: Option<String>,
    pub allow_offline_read: bool,
    pub update_url: String,
    pub notice_id: Option<String>,
    pub note: Option<String>,
}

/// Pre-evaluated pause for a specific feature screen route (computed in Rust with `vtop_all`
/// fallback already resolved).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct RoutePause {
    pub route_id: String,
    pub paused: PausedScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
#[serde(rename_all = "snake_case")]
pub enum ScopeMode {
    #[default]
    Paused,
    CacheOnly,
    BackgroundOff,
    RouteDirect,
    RouteProxy,
    BackupFirst,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ScopeRule {
    pub scope: String,
    pub mode: ScopeMode,
    pub below_pack: Option<u32>,
}

/// Evaluated client config snapshot exposed on [`crate::shell::ShellView`].
/// Defaults to empty/open: zero paused scopes, zero notices, no update banner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ClientConfigView {
    pub synced: bool,
    pub updated_at: u64,
    pub app_build: u64,
    pub app_version: String,
    pub install_channel: InstallChannel,
    pub update: Option<ClientUpdateInfo>,
    /// Active, matching, non-expired, non-dismissed notices sorted by severity desc then
    /// `updated_at` desc.
    pub notices: Vec<ClientNotice>,
    /// All active matching non-expired notices, including dismissed ones, so tapping a
    /// kill-switch's "Read note" can always resolve its `notice_id`.
    pub all_matching_notices: Vec<ClientNotice>,
    /// Evaluated active kill-switches for this build and clock reading.
    pub scope_rules: Vec<ScopeRule>,
    pub paused_scopes: Vec<PausedScope>,
    /// Pre-evaluated sign-in pause (`vtop_login` or `vtop_all`).
    pub login_paused: Option<PausedScope>,
    /// Pre-evaluated VTOP write pause (`vtop_writes` or `vtop_all`).
    pub writes_paused: Option<PausedScope>,
    /// Pre-evaluated per-route page pauses (including `vtop_all` fallback).
    pub page_pauses: Vec<RoutePause>,
    /// Canonical single label for update buttons on this install channel (e.g. "Update on Google Play").
    pub update_button_label: String,
}

impl ClientConfigView {
    pub fn scope_rule(&self, scope: &str) -> Option<&ScopeRule> {
        self.scope_rules
            .iter()
            .find(|r| r.scope == scope)
            .or_else(|| {
                self.scope_rules
                    .iter()
                    .find(|r| falls_back_to_vtop_all(scope) && r.scope == SCOPE_VTOP_ALL)
            })
    }
    pub fn scope_mode(&self, scope: &str) -> Option<ScopeMode> {
        self.scope_rule(scope).map(|rule| rule.mode)
    }
    pub fn is_scope_paused(&self, scope: &str) -> bool {
        self.scope_mode(scope) == Some(ScopeMode::Paused)
    }
    /// Returns the active [`PausedScope`] for `scope`, applying hierarchical fallback:
    /// - `vtop_login`, `vtop_writes`, `background_sync`, and any `page:...` check an exact match
    ///   first, then fall back to `vtop_all`.
    /// - `vitian_backup` checks ONLY `vitian_backup` (never `vtop_all`).
    /// - Any other scope checks an exact match only.
    pub fn paused_for(&self, scope: &str) -> Option<&PausedScope> {
        if self
            .scope_mode(scope)
            .is_some_and(|mode| mode != ScopeMode::Paused)
        {
            return None;
        }
        if let Some(exact) = self.paused_scopes.iter().find(|entry| entry.scope == scope) {
            return Some(exact);
        }
        if falls_back_to_vtop_all(scope) {
            return self
                .paused_scopes
                .iter()
                .find(|entry| entry.scope == SCOPE_VTOP_ALL);
        }
        None
    }

    pub fn is_login_paused(&self) -> bool {
        self.paused_for(SCOPE_VTOP_LOGIN).is_some()
    }

    pub fn is_background_sync_paused(&self) -> bool {
        self.paused_for(SCOPE_BACKGROUND_SYNC).is_some()
    }

    pub fn is_vitian_paused(&self) -> bool {
        self.paused_for(SCOPE_VITIAN_BACKUP).is_some()
    }

    pub fn is_page_paused(&self, spec_name: &str) -> Option<&PausedScope> {
        self.paused_for(&page_scope(spec_name))
    }

    /// Looks up a notice by id across both visible and dismissed matching notices.
    pub fn notice_by_id(&self, id: &str) -> Option<&ClientNotice> {
        self.all_matching_notices
            .iter()
            .find(|n| n.id == id)
            .or_else(|| self.notices.iter().find(|n| n.id == id))
    }
}

const ROUTE_SCOPES: &[(&str, &str)] = &[
    ("attendance", "page:attendance"),
    ("timetable", "page:timetable"),
    ("marks", "page:marks"),
    ("exams", "page:exams"),
    ("grades", "page:grade_history"),
    ("calendar", "page:academic_calendar"),
    ("outing", "page:outing_general"),
    ("biometric", "page:biometric"),
    ("coursepage", "page:course_page"),
    ("profile", "page:profile"),
    ("faculty", "page:faculty_directory"),
];

/// Maps a Kotlin feature route id to its canonical kill-switch scope.
pub fn route_to_scope(route_id: &str) -> Option<&'static str> {
    ROUTE_SCOPES
        .iter()
        .find_map(|&(route, scope)| (route == route_id).then_some(scope))
}

/// Human-readable student-facing label for a kill-switch scope.
pub fn scope_label(scope: &str) -> String {
    match scope {
        SCOPE_VTOP_LOGIN => "Sign-in".to_owned(),
        SCOPE_VTOP_ALL => "All VTOP".to_owned(),
        SCOPE_VTOP_WRITES => "Outing requests".to_owned(),
        SCOPE_BACKGROUND_SYNC => "Background sync".to_owned(),
        SCOPE_VITIAN_BACKUP => "VITian backup".to_owned(),
        "page:attendance" => "Attendance".to_owned(),
        "page:timetable" => "Timetable".to_owned(),
        "page:marks" => "Marks".to_owned(),
        "page:exams" => "Exams".to_owned(),
        "page:grade_history" => "Grades".to_owned(),
        "page:academic_calendar" => "Calendar".to_owned(),
        "page:outing_general" => "Outings".to_owned(),
        "page:biometric" => "Biometric".to_owned(),
        "page:course_page" => "Course page".to_owned(),
        "page:profile" => "Profile".to_owned(),
        "page:faculty_directory" => "Faculty".to_owned(),
        other => {
            let clean = other
                .strip_prefix("page:")
                .unwrap_or(other)
                .replace('_', " ");
            let mut chars = clean.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

fn is_vtop_scope(scope: &str) -> bool {
    scope == SCOPE_VTOP_ALL || falls_back_to_vtop_all(scope)
}

fn falls_back_to_vtop_all(scope: &str) -> bool {
    matches!(
        scope,
        SCOPE_VTOP_LOGIN | SCOPE_VTOP_WRITES | SCOPE_BACKGROUND_SYNC
    ) || scope.starts_with("page:")
}

/// Deterministic developer-settings preview presets for client config UI states.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ConfigPreviewKind {
    #[default]
    Off,
    LoginPaused,
    VtopNotice,
    AttendancePaused,
    UpdatePill,
    ForceUpdate,
}

/// Wire payload returned by Convex `config:status` and `GET /v1/config`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WireClientConfig {
    pub schema: i64,
    pub updated_at: u64,
    pub version_policy: Option<WireVersionPolicy>,
    #[serde(
        default,
        deserialize_with = "deserialize_script_pack",
        skip_serializing_if = "Option::is_none"
    )]
    pub script_pack: Option<PackAdvertisement>,
    #[serde(
        default,
        deserialize_with = "deserialize_script_packs",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub script_packs: BTreeMap<PackChannel, PackAdvertisement>,
    pub kill_switches: Vec<WireKillSwitch>,
    pub notices: Vec<WireClientNotice>,
}

// A bad optional advertisement must not discard unrelated kill-switches. Apply the same
// URL check to live config and to the cached copy read directly through serde.
fn deserialize_script_pack<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PackAdvertisement>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value::<PackAdvertisement>(value)
        .ok()
        .and_then(|mut pack| {
            pack.url = sanitize_https_url(Some(&pack.url))?;
            Some(pack)
        }))
}

fn deserialize_script_packs<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<PackChannel, PackAdvertisement>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut packs = BTreeMap::new();
    if let Some(entries) = value.as_object() {
        for (name, ad) in entries {
            if let Ok(channel) = PackChannel::deserialize(serde_json::Value::String(name.clone()))
                && let Ok(Some(pack)) = deserialize_script_pack(ad.clone())
                && pack.channel == channel
            {
                packs.insert(pack.channel, pack);
            }
        }
    }
    Ok(packs)
}

impl WireClientConfig {
    pub fn script_pack_for(&self, channel: PackChannel) -> Option<&PackAdvertisement> {
        self.script_packs.get(&channel).or_else(|| {
            self.script_pack
                .as_ref()
                .filter(|pack| channel == PackChannel::Stable && pack.channel == channel)
        })
    }

    /// Parses a raw JSON value into [`WireClientConfig`]. Returns `None` on malformed JSON or any
    /// schema other than [`CLIENT_CONFIG_SCHEMA`] so older builds fail open safely.
    pub fn parse_value(value: serde_json::Value) -> Option<Self> {
        let schema = value.get("schema").and_then(serde_json::Value::as_i64)?;
        if schema != CLIENT_CONFIG_SCHEMA {
            return None;
        }
        serde_json::from_value(value).ok()
    }
}

/// Wire representation of `versionPolicy` in [`WireClientConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WireVersionPolicy {
    pub min_build: Option<u64>,
    pub latest_build: Option<u64>,
    pub latest_version: Option<String>,
    pub allow_offline_read: bool,
    pub play_url: Option<String>,
    pub sideload_url: Option<String>,
    pub notice_id: Option<String>,
    pub note: Option<String>,
}

impl Default for WireVersionPolicy {
    fn default() -> Self {
        Self {
            min_build: None,
            latest_build: None,
            latest_version: None,
            allow_offline_read: true,
            play_url: None,
            sideload_url: None,
            notice_id: None,
            note: None,
        }
    }
}

/// Wire representation of an entry in `killSwitches` in [`WireClientConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WireKillSwitch {
    pub mode: ScopeMode,
    pub scope: String,
    pub below_build: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below_pack: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<PackChannel>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub notice_id: Option<String>,
    pub expires_at: Option<u64>,
}

/// Wire representation of an entry in `notices` in [`WireClientConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WireClientNotice {
    pub id: String,
    pub revision: u32,
    pub severity: NoticeSeverity,
    pub title: String,
    pub short_message: String,
    pub body: String,
    pub below_build: Option<u64>,
    pub min_build: Option<u64>,
    pub channels: Option<Vec<InstallChannel>>,
    pub dismissible: bool,
    pub action_label: Option<String>,
    pub action_url: Option<String>,
    pub affected_scopes: Vec<String>,
    pub expires_at: Option<u64>,
    pub updated_at: u64,
}

impl Default for WireClientNotice {
    fn default() -> Self {
        Self {
            id: String::new(),
            revision: 1,
            severity: NoticeSeverity::Info,
            title: String::new(),
            short_message: String::new(),
            body: String::new(),
            below_build: None,
            min_build: None,
            channels: None,
            dismissible: false,
            action_label: None,
            action_url: None,
            affected_scopes: Vec::new(),
            expires_at: None,
            updated_at: 0,
        }
    }
}

/// Running app build metadata passed into [`evaluate_client_config`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientRuntimeInfo {
    pub app_build: u64,
    pub app_version: String,
    pub install_channel: InstallChannel,
}

/// Pure evaluator turning a [`WireClientConfig`] into a [`ClientConfigView`] for the current app
/// build, install channel, dismissed notice revisions, and clock timestamp (`now_secs`).
pub fn evaluate_client_config(
    wire: &WireClientConfig,
    runtime: &ClientRuntimeInfo,
    dismissed: &BTreeMap<String, u32>,
    now_secs: u64,
) -> ClientConfigView {
    // Before the pack manager reports an active slot, the embedded baseline is version 1.
    evaluate_client_config_with_pack(wire, runtime, 1, dismissed, now_secs)
}

/// Evaluate against the running pack, never the version merely advertised for download.
pub fn evaluate_client_config_with_pack(
    wire: &WireClientConfig,
    runtime: &ClientRuntimeInfo,
    active_pack_version: u32,
    dismissed: &BTreeMap<String, u32>,
    now_secs: u64,
) -> ClientConfigView {
    evaluate_for_channel(
        wire,
        runtime,
        active_pack_version,
        PackChannel::Stable,
        dismissed,
        now_secs,
    )
}

pub fn evaluate_for_channel(
    wire: &WireClientConfig,
    runtime: &ClientRuntimeInfo,
    active_pack_version: u32,
    channel: PackChannel,
    dismissed: &BTreeMap<String, u32>,
    now_secs: u64,
) -> ClientConfigView {
    let resolved_update_url =
        resolve_update_url(wire.version_policy.as_ref(), runtime.install_channel);
    let latest_version = wire
        .version_policy
        .as_ref()
        .and_then(|p| non_empty_trimmed(p.latest_version.as_deref()));
    let update_button_label =
        format_update_button_label(runtime.install_channel, latest_version.as_deref());

    let update = wire.version_policy.as_ref().map(|policy| {
        let force_update = policy
            .min_build
            .is_some_and(|min| runtime.app_build > 0 && runtime.app_build < min);
        let update_available = force_update
            || policy
                .latest_build
                .is_some_and(|latest| runtime.app_build > 0 && runtime.app_build < latest);
        ClientUpdateInfo {
            force_update,
            update_available,
            min_build: policy.min_build,
            latest_build: policy.latest_build,
            latest_version: latest_version.clone(),
            allow_offline_read: policy.allow_offline_read,
            update_url: resolved_update_url.clone(),
            notice_id: non_empty_trimmed(policy.notice_id.as_deref()),
            note: non_empty_trimmed(policy.note.as_deref()),
        }
    });

    let mut seen_scopes = BTreeSet::new();
    let mut scope_rules = Vec::new();
    let mut paused_scopes = Vec::new();
    for ks in &wire.kill_switches {
        let scope = ks.scope.trim();
        if scope.is_empty() || is_expired(ks.expires_at, now_secs) {
            continue;
        }
        if ks.channel.is_some_and(|ch| ch != channel)
            || !matches_below_build(ks.below_build, runtime.app_build)
            || !kill_switch_blocked(ks.below_pack, active_pack_version)
        {
            continue;
        }
        if !seen_scopes.insert(scope.to_owned()) {
            continue;
        }
        scope_rules.push(ScopeRule {
            scope: scope.to_owned(),
            mode: ks.mode,
            below_pack: ks.below_pack,
        });
        if ks.mode != ScopeMode::Paused {
            continue;
        }
        let title = non_empty_trimmed(ks.title.as_deref())
            .unwrap_or_else(|| default_pause_title(scope, ks.below_build));
        let message = non_empty_trimmed(ks.message.as_deref())
            .unwrap_or_else(|| default_pause_message(scope, ks.below_build));
        let (eta_short, eta_detail) = format_eta(ks.expires_at, now_secs, true);
        let fix_action = if ks.below_build.is_some() {
            StatusFixAction::Update {
                url: resolved_update_url.clone(),
                label: update_button_label.clone(),
            }
        } else {
            StatusFixAction::Wait
        };
        paused_scopes.push(PausedScope {
            scope: scope.to_owned(),
            label: scope_label(scope),
            title,
            message,
            notice_id: non_empty_trimmed(ks.notice_id.as_deref()),
            fix_build: ks.below_build,
            update_url: ks.below_build.map(|_| resolved_update_url.clone()),
            expires_at: ks.expires_at,
            eta_short,
            eta_detail,
            fix_action,
            is_vtop_scope: is_vtop_scope(scope),
        });
    }

    let mut all_matching_notices = Vec::new();
    for notice in &wire.notices {
        let id = notice.id.trim();
        let title = notice.title.trim();
        let body = notice.body.trim();
        let short_message = {
            let trimmed = notice.short_message.trim();
            if trimmed.is_empty() { body } else { trimmed }
        };
        if id.is_empty() || title.is_empty() || is_expired(notice.expires_at, now_secs) {
            continue;
        }
        if !matches_below_build(notice.below_build, runtime.app_build)
            || !matches_min_build(notice.min_build, runtime.app_build)
        {
            continue;
        }
        let channel_matches = notice
            .channels
            .as_ref()
            .is_none_or(|list| list.is_empty() || list.contains(&runtime.install_channel));
        if !channel_matches {
            continue;
        }
        let affected_scopes: Vec<String> = notice
            .affected_scopes
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let mut linked_labels = Vec::new();
        let mut seen_labels = BTreeSet::new();
        let mut notice_vtop = false;
        for paused in paused_scopes
            .iter()
            .filter(|p| p.notice_id.as_deref() == Some(id))
        {
            if paused.is_vtop_scope {
                notice_vtop = true;
            }
            if seen_labels.insert(paused.label.clone()) {
                linked_labels.push(paused.label.clone());
            }
        }
        for scope in &affected_scopes {
            if is_vtop_scope(scope) {
                notice_vtop = true;
            }
            let label = scope_label(scope);
            if !label.is_empty() && seen_labels.insert(label.clone()) {
                linked_labels.push(label);
            }
        }
        let action_label = non_empty_trimmed(notice.action_label.as_deref());
        let action_url = sanitize_https_url(notice.action_url.as_deref());
        let fix_action = if notice.below_build.is_some() {
            StatusFixAction::Update {
                url: resolved_update_url.clone(),
                label: update_button_label.clone(),
            }
        } else if let Some(url) = action_url.clone() {
            StatusFixAction::Link {
                label: action_label
                    .clone()
                    .unwrap_or_else(|| "Open link".to_owned()),
                url,
            }
        } else {
            StatusFixAction::Wait
        };
        let (eta_short, eta_detail) = format_eta(notice.expires_at, now_secs, false);
        all_matching_notices.push(ClientNotice {
            id: id.to_owned(),
            revision: notice.revision,
            severity: notice.severity,
            title: title.to_owned(),
            short_message: short_message.to_owned(),
            body: body.to_owned(),
            below_build: notice.below_build,
            dismissible: notice.dismissible,
            action_label,
            action_url,
            affected_scopes,
            affected_scope_labels: linked_labels,
            updated_at: notice.updated_at,
            expires_at: notice.expires_at,
            eta_short,
            eta_detail,
            fix_action,
            is_vtop_scope: notice_vtop,
        });
    }

    all_matching_notices.sort_by(|a, b| {
        b.severity
            .rank()
            .cmp(&a.severity.rank())
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });

    let notices = all_matching_notices
        .iter()
        .filter(|notice| {
            !(notice.dismissible
                && dismissed
                    .get(&notice.id)
                    .is_some_and(|&rev| rev >= notice.revision))
        })
        .cloned()
        .collect();

    let mut view = ClientConfigView {
        synced: true,
        updated_at: wire.updated_at,
        app_build: runtime.app_build,
        app_version: runtime.app_version.clone(),
        install_channel: runtime.install_channel,
        update,
        notices,
        all_matching_notices,
        scope_rules,
        paused_scopes,
        login_paused: None,
        writes_paused: None,
        page_pauses: Vec::new(),
        update_button_label,
    };
    view.login_paused = view.paused_for(SCOPE_VTOP_LOGIN).cloned();
    view.writes_paused = view.paused_for(SCOPE_VTOP_WRITES).cloned();
    view.page_pauses = ROUTE_SCOPES
        .iter()
        .filter_map(|&(route_id, scope)| {
            view.paused_for(scope).cloned().map(|paused| RoutePause {
                route_id: route_id.to_owned(),
                paused,
            })
        })
        .collect();
    view
}

/// Generates a deterministic [`ClientConfigView`] for Developer Settings previews on-device or on
/// the emulator.
pub fn client_config_preview(
    kind: ConfigPreviewKind,
    runtime: &ClientRuntimeInfo,
    now_secs: u64,
) -> ClientConfigView {
    if kind == ConfigPreviewKind::Off {
        return ClientConfigView {
            app_build: runtime.app_build,
            app_version: runtime.app_version.clone(),
            install_channel: runtime.install_channel,
            update_button_label: format_update_button_label(runtime.install_channel, None),
            ..ClientConfigView::default()
        };
    }

    // Use a realistic fallback build number when `app_build == 0` so build-gated previews still
    // render deterministically in tests and dev builds.
    let effective_build = if runtime.app_build > 0 {
        runtime.app_build
    } else {
        3_002_607
    };
    let effective_runtime = ClientRuntimeInfo {
        app_build: effective_build,
        app_version: runtime.app_version.clone(),
        install_channel: runtime.install_channel,
    };
    let next_build = effective_build.saturating_add(1);
    let expires_at = Some(now_secs.saturating_add(2 * 3_600));

    let wire = match kind {
        ConfigPreviewKind::Off => WireClientConfig::default(),
        ConfigPreviewKind::LoginPaused => WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: now_secs,
            version_policy: Some(WireVersionPolicy {
                min_build: None,
                latest_build: Some(next_build),
                latest_version: Some("3.2.7".into()),
                allow_offline_read: true,
                play_url: None,
                sideload_url: None,
                notice_id: Some("preview-login-paused".into()),
                note: Some("Update Vitap Mate to sign in with the latest VTOP flow.".into()),
            }),
            kill_switches: vec![WireKillSwitch {
                mode:ScopeMode::Paused,
                scope: SCOPE_VTOP_LOGIN.into(),
                below_build: Some(next_build),
                below_pack: None,
                channel: None,
                title: Some("Sign-in paused on this version".into()),
                message: Some(
                    "VTOP changed its login flow. Update Vitap Mate to sign in safely.".into(),
                ),
                notice_id: Some("preview-login-paused".into()),
                expires_at,
            }],
            notices: vec![WireClientNotice {
                id: "preview-login-paused".into(),
                revision: 1,
                severity: NoticeSeverity::Danger,
                title: "VTOP login changed".into(),
                short_message:
                    "Sign-in is paused on older versions so your account isn't locked.".into(),
                body: "VTOP updated its sign-in page. Update to the latest Vitap Mate release for the fix."
                    .into(),
                below_build: Some(next_build),
                min_build: None,
                channels: None,
                dismissible: false,
                action_label: None,
                action_url: None,
                affected_scopes: vec![SCOPE_VTOP_LOGIN.into()],
                expires_at,
                updated_at: now_secs,
            }],
        },
        ConfigPreviewKind::VtopNotice => WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: now_secs,
            version_policy: None,
            kill_switches: Vec::new(),
            notices: vec![WireClientNotice {
                id: "preview-vtop-notice".into(),
                revision: 1,
                severity: NoticeSeverity::Warning,
                title: "VTOP is slow right now".into(),
                short_message: "Refreshes may take longer than usual during VTOP maintenance."
                    .into(),
                body: "VTOP is responding slowly right now. Your saved pages are still available to view, and refreshing will resume normally once VTOP recovers."
                    .into(),
                below_build: None,
                min_build: None,
                channels: None,
                dismissible: true,
                action_label: None,
                action_url: None,
                affected_scopes: Vec::new(),
                expires_at,
                updated_at: now_secs,
            }],
        },
        ConfigPreviewKind::AttendancePaused => WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: now_secs,
            version_policy: None,
            kill_switches: vec![WireKillSwitch {
                mode:ScopeMode::Paused,
                scope: page_scope("attendance"),
                below_build: Some(next_build),
                below_pack: None,
                channel: None,
                title: Some("Attendance refresh paused".into()),
                message: Some(
                    "VTOP updated its attendance layout. Update Vitap Mate to refresh attendance; your saved records remain visible."
                        .into(),
                ),
                notice_id: Some("preview-attendance-paused".into()),
                expires_at,
            }],
            notices: vec![WireClientNotice {
                id: "preview-attendance-paused".into(),
                revision: 1,
                severity: NoticeSeverity::Warning,
                title: "Attendance layout changed on VTOP".into(),
                short_message: "Attendance refresh is paused on this version until you update."
                    .into(),
                body: "VTOP changed the attendance table markup. Update Vitap Mate to refresh attendance cleanly while keeping your saved attendance visible."
                    .into(),
                below_build: Some(next_build),
                min_build: None,
                channels: None,
                dismissible: true,
                action_label: None,
                action_url: None,
                affected_scopes: vec![page_scope("attendance")],
                expires_at,
                updated_at: now_secs,
            }],
        },
        ConfigPreviewKind::UpdatePill => WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: now_secs,
            version_policy: Some(WireVersionPolicy {
                min_build: None,
                latest_build: Some(next_build),
                latest_version: Some("3.2.7".into()),
                allow_offline_read: true,
                play_url: None,
                sideload_url: None,
                notice_id: None,
                note: Some("A new Vitap Mate update is available with VTOP fixes.".into()),
            }),
            kill_switches: Vec::new(),
            notices: Vec::new(),
        },
        ConfigPreviewKind::ForceUpdate => WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: now_secs,
            version_policy: Some(WireVersionPolicy {
                min_build: Some(next_build),
                latest_build: Some(next_build),
                latest_version: Some("3.2.7".into()),
                allow_offline_read: true,
                play_url: None,
                sideload_url: None,
                notice_id: Some("preview-force-update".into()),
                note: Some("VTOP changed its session format. Update to keep syncing.".into()),
            }),
            kill_switches: vec![WireKillSwitch {
                mode:ScopeMode::Paused,
                scope: SCOPE_VTOP_ALL.into(),
                below_build: Some(next_build),
                below_pack: None,
                channel: None,
                title: Some("Update required to sync with VTOP".into()),
                message: Some(
                    "VTOP changed its session format. Update Vitap Mate to resume syncing.".into(),
                ),
                notice_id: Some("preview-force-update".into()),
                expires_at,
            }],
            notices: vec![WireClientNotice {
                id: "preview-force-update".into(),
                revision: 1,
                severity: NoticeSeverity::Danger,
                title: "Update required for VTOP sync".into(),
                short_message: "This version can no longer sync with VTOP. Update to continue."
                    .into(),
                body: "VTOP changed its session format. Update to the latest Vitap Mate release to keep syncing. Your saved pages remain readable offline."
                    .into(),
                below_build: Some(next_build),
                min_build: None,
                channels: None,
                dismissible: false,
                action_label: None,
                action_url: None,
                affected_scopes: vec![SCOPE_VTOP_ALL.into()],
                expires_at,
                updated_at: now_secs,
            }],
        },
    };

    let mut view = evaluate_client_config(&wire, &effective_runtime, &BTreeMap::new(), now_secs);
    view.app_build = runtime.app_build;
    view
}

fn is_expired(expires_at: Option<u64>, now_secs: u64) -> bool {
    expires_at.is_some_and(|exp| now_secs >= exp)
}

fn matches_below_build(below_build: Option<u64>, app_build: u64) -> bool {
    below_build.is_none_or(|b| app_build > 0 && app_build < b)
}

fn matches_min_build(min_build: Option<u64>, app_build: u64) -> bool {
    min_build.is_none_or(|m| app_build > 0 && app_build >= m)
}

fn non_empty_trimmed(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub(crate) fn sanitize_https_url(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    let rest = trimmed.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    // A user-info part (`https://google.com@evil.example`) makes the real host the one after `@`.
    if host.is_empty()
        || host.contains('@')
        || trimmed.chars().any(char::is_control)
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn resolve_update_url(policy: Option<&WireVersionPolicy>, channel: InstallChannel) -> String {
    let candidate = policy.and_then(|p| match channel {
        InstallChannel::Play => p.play_url.as_deref(),
        InstallChannel::Sideload | InstallChannel::Debug => p.sideload_url.as_deref(),
    });
    sanitize_https_url(candidate).unwrap_or_else(|| channel.default_update_url().to_owned())
}

fn format_update_button_label(channel: InstallChannel, latest_version: Option<&str>) -> String {
    match channel {
        InstallChannel::Play => "Update on Google Play".to_owned(),
        InstallChannel::Sideload | InstallChannel::Debug => match latest_version {
            Some(ver) => format!("Download v{ver} APK"),
            None => "Download APK".to_owned(),
        },
    }
}

/// Formats an IST-local ETA when `expires_at` is ahead of `now_secs` by at most 48 hours.
fn format_eta(
    expires_at: Option<u64>,
    now_secs: u64,
    is_pause: bool,
) -> (Option<String>, Option<String>) {
    const MAX_ETA_HORIZON_SECS: u64 = 48 * 3_600;
    let Some(exp) = expires_at else {
        return (None, None);
    };
    let Some(delta) = exp.checked_sub(now_secs) else {
        return (None, None);
    };
    if delta == 0 || delta > MAX_ETA_HORIZON_SECS {
        return (None, None);
    }
    let Ok(now_ms) = i64::try_from(now_secs.saturating_mul(1_000)) else {
        return (None, None);
    };
    let Ok(exp_ms) = i64::try_from(exp.saturating_mul(1_000)) else {
        return (None, None);
    };
    let (now_day, _) = dates::ist_day_and_minute(now_ms);
    let (exp_day, exp_min) = dates::ist_day_and_minute(exp_ms);
    let clock = format_12h(exp_min);
    let day_diff = exp_day - now_day;
    let (short_prefix, detail_prefix) = if is_pause {
        ("Back", "Expected back")
    } else {
        ("Until", "Active until")
    };
    let (short, detail) = if day_diff <= 0 {
        (
            format!("{short_prefix} ~{clock}"),
            format!("{detail_prefix} around {clock}"),
        )
    } else if day_diff == 1 {
        (
            format!("{short_prefix} tomorrow {clock}"),
            format!("{detail_prefix} tomorrow around {clock}"),
        )
    } else {
        let (_, month, day) = dates::civil_date(exp_day);
        let mon = dates::month_short(month).unwrap_or("");
        (
            format!("{short_prefix} {mon} {day}, {clock}"),
            format!("{detail_prefix} {mon} {day} around {clock}"),
        )
    };
    (Some(short), Some(detail))
}

fn format_12h(minute_of_day: i32) -> String {
    let clamped = minute_of_day.rem_euclid(1_440);
    let hour24 = clamped / 60;
    let minute = clamped % 60;
    let suffix = if hour24 < 12 { "AM" } else { "PM" };
    let hour12 = match hour24 % 12 {
        0 => 12,
        h => h,
    };
    if minute == 0 {
        format!("{hour12} {suffix}")
    } else {
        format!("{hour12}:{minute:02} {suffix}")
    }
}

fn default_pause_title(scope: &str, below_build: Option<u64>) -> String {
    if below_build.is_some() {
        match scope {
            SCOPE_VTOP_LOGIN => "Sign-in needs an update".to_owned(),
            SCOPE_VTOP_WRITES => "Outing requests need an update".to_owned(),
            SCOPE_BACKGROUND_SYNC => "Background sync needs an update".to_owned(),
            SCOPE_VITIAN_BACKUP => "VITian backup needs an update".to_owned(),
            SCOPE_VTOP_ALL => "VTOP sync needs an update".to_owned(),
            other if other.starts_with("page:") => {
                format!("{} needs an update", scope_label(other))
            }
            _ => "Update needed on this version".to_owned(),
        }
    } else {
        match scope {
            SCOPE_VTOP_LOGIN => "Sign-in paused for maintenance".to_owned(),
            SCOPE_VTOP_WRITES => "Outing requests paused".to_owned(),
            SCOPE_BACKGROUND_SYNC => "Background sync paused".to_owned(),
            SCOPE_VITIAN_BACKUP => "VITian backup paused".to_owned(),
            SCOPE_VTOP_ALL => "VTOP paused for maintenance".to_owned(),
            other if other.starts_with("page:") => {
                format!("{} paused for maintenance", scope_label(other))
            }
            _ => "Paused for maintenance".to_owned(),
        }
    }
}

fn default_pause_message(scope: &str, below_build: Option<u64>) -> String {
    if below_build.is_some() {
        match scope {
            SCOPE_VTOP_LOGIN => "Update Vitap Mate to sign in to VTOP safely.",
            SCOPE_VTOP_WRITES => "Update Vitap Mate before submitting changes to VTOP.",
            SCOPE_BACKGROUND_SYNC => "Update Vitap Mate to resume background sync.",
            SCOPE_VITIAN_BACKUP => "Update Vitap Mate to use VITian backup.",
            _ => "Update Vitap Mate to keep refreshing from VTOP. Your saved data is still available to view.",
        }
    } else {
        match scope {
            SCOPE_VTOP_LOGIN => {
                "VTOP sign-in is paused during VTOP maintenance. Please check back soon."
            }
            SCOPE_VTOP_WRITES => {
                "Submitting changes to VTOP is paused during VTOP maintenance. Please check back soon."
            }
            SCOPE_BACKGROUND_SYNC => {
                "Background sync is paused during VTOP maintenance. Please check back soon."
            }
            SCOPE_VITIAN_BACKUP => {
                "VITian backup is paused for maintenance. Please check back soon."
            }
            _ => "Refreshing from VTOP is paused during VTOP maintenance. Your saved data is still available to view.",
        }
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: u64 = 1_797_150_000;

    fn sample_wire_json() -> serde_json::Value {
        json!({
            "schema": 1,
            "updatedAt": 1_797_100_000_u64,
            "versionPolicy": {
                "minBuild": 3_002_700_u64,
                "latestBuild": 3_002_700_u64,
                "latestVersion": "3.2.7",
                "allowOfflineRead": true,
                "playUrl": "https://play.google.com/store/apps/details?id=com.vitap_pal.app",
                "sideloadUrl": "https://github.com/itsAster0/vitap-mate/releases/latest",
                "noticeId": "vtop-login-1209",
                "note": "VTOP changed its session format. Update to keep syncing."
            },
            "killSwitches": [
                {
                    "scope": "vtop_login",
                    "belowBuild": 3_002_700_u64,
                    "title": "Sign-in paused on this version",
                    "message": "VTOP changed its login flow. Update Vitap Mate to sign in safely.",
                    "noticeId": "vtop-login-1209",
                    "expiresAt": 1_797_200_000_u64
                }
            ],
            "notices": [
                {
                    "id": "vtop-login-1209",
                    "revision": 1,
                    "severity": "danger",
                    "title": "VTOP login changed",
                    "shortMessage": "Sign-in is paused on older versions so your account isn't locked.",
                    "body": "VTOP updated its sign-in page. Update to v3.2.7 for the fix.",
                    "belowBuild": 3_002_700_u64,
                    "minBuild": null,
                    "channels": ["play", "sideload"],
                    "dismissible": false,
                    "actionLabel": null,
                    "actionUrl": null,
                    "affectedScopes": ["vtop_login", "page:attendance"],
                    "expiresAt": 1_797_200_000_u64,
                    "updatedAt": 1_797_100_000_u64
                }
            ]
        })
    }

    fn runtime(build: u64, channel: InstallChannel) -> ClientRuntimeInfo {
        ClientRuntimeInfo {
            app_build: build,
            app_version: "3.2.6".into(),
            install_channel: channel,
        }
    }

    #[test]
    fn https_urls_with_a_user_name_are_refused() {
        assert_eq!(
            sanitize_https_url(Some("https://google.com@evil.example")),
            None
        );
        assert_eq!(
            sanitize_https_url(Some("https://a.example/@x")).as_deref(),
            Some("https://a.example/@x")
        );
    }

    #[test]
    fn wire_json_roundtrip_and_unknown_schema_fails_open() {
        let parsed = WireClientConfig::parse_value(sample_wire_json()).expect("valid schema 1");
        assert_eq!(parsed.schema, CLIENT_CONFIG_SCHEMA);
        assert_eq!(parsed.updated_at, 1_797_100_000);
        assert_eq!(parsed.kill_switches.len(), 1);
        assert_eq!(parsed.notices.len(), 1);

        let serialized = serde_json::to_value(&parsed).expect("serialize wire config");
        assert!(serialized.get("scriptPack").is_none());
        assert!(serialized["killSwitches"][0].get("belowPack").is_none());
        let reparsed = WireClientConfig::parse_value(serialized).expect("reparse wire config");
        assert_eq!(parsed, reparsed);

        let mut future = sample_wire_json();
        future["schema"] = json!(2);
        assert!(WireClientConfig::parse_value(future).is_none());

        let missing_schema = json!({ "updatedAt": 123 });
        assert!(WireClientConfig::parse_value(missing_schema).is_none());
        assert!(WireClientConfig::parse_value(json!("not-an-object")).is_none());
    }

    #[test]
    fn script_pack_roundtrips_and_invalid_ads_do_not_hide_switches() {
        let mut raw = sample_wire_json();
        raw["killSwitches"][0]["belowPack"] = json!(5);
        raw["scriptPack"] = json!({
            "channel": "stable", "version": 5, "api": 0, "minEngine": 1,
            "archiveSha256": "a".repeat(64), "archiveBytes": 1234,
            "url": "https://packs.example.com/5.tar.gz",
            "manifestJson": "{\"version\":5}\n", "signatureB64": "signed",
            "rolloutPct": 50, "pinnedSha256": null,
        });
        let wire = WireClientConfig::parse_value(raw.clone()).unwrap();
        let serialized = serde_json::to_value(&wire).unwrap();
        assert_eq!(serialized["killSwitches"][0]["belowPack"], 5);
        assert_eq!(
            serialized["scriptPack"]["manifestJson"],
            raw["scriptPack"]["manifestJson"]
        );
        assert_eq!(wire.script_pack.as_ref().unwrap().version, 5);
        assert_eq!(WireClientConfig::parse_value(serialized).unwrap(), wire);

        for url in [
            "http://packs.example.com",
            "https://user@host",
            "https://u:p@host",
            "https:///path",
        ] {
            raw["scriptPack"]["url"] = json!(url);
            let parsed = WireClientConfig::parse_value(raw.clone()).unwrap();
            assert!(parsed.script_pack.is_none());
            assert_eq!(parsed.kill_switches[0].below_pack, Some(5));
        }
        for bad in [json!(null), json!({"version": 5})] {
            raw["scriptPack"] = bad;
            let cached: WireClientConfig = serde_json::from_value(raw.clone()).unwrap();
            assert!(cached.script_pack.is_none());
            assert_eq!(cached.kill_switches[0].below_pack, Some(5));
        }
    }

    #[test]
    fn channel_packs_fall_back_only_for_stable_and_switches_filter_before_dedup() {
        let ad = |channel: &str, version| {
            json!({
                "channel": channel, "version": version, "api": 0, "minEngine": 1,
                "archiveSha256": "a".repeat(64), "archiveBytes": 1234,
                "url": "https://packs.example.com/5.tar.gz",
                "manifestJson": "{}", "signatureB64": "signed", "rolloutPct": 100
            })
        };
        let mut raw = json!({"schema":1,"scriptPack":ad("stable", 1),
            "scriptPacks":{"dev":ad("preview", 10),"preview":ad("preview", 4)},
            "killSwitches":[{"channel":"dev","scope":"vtop_login"},{"scope":"page:marks"}]});
        let wire = WireClientConfig::parse_value(raw.clone()).unwrap();
        assert_eq!(
            wire.script_pack_for(PackChannel::Stable).unwrap().version,
            1
        );
        assert_eq!(
            wire.script_pack_for(PackChannel::Preview).unwrap().version,
            4
        );
        assert!(wire.script_pack_for(PackChannel::Dev).is_none());
        raw["scriptPacks"]["stable"] = ad("stable", 2);
        let wire = WireClientConfig::parse_value(raw).unwrap();
        assert_eq!(
            wire.script_pack_for(PackChannel::Stable).unwrap().version,
            2
        );
        for channel in [PackChannel::Stable, PackChannel::Preview, PackChannel::Dev] {
            let view = evaluate_for_channel(
                &wire,
                &runtime(10, InstallChannel::Play),
                1,
                channel,
                &BTreeMap::new(),
                NOW,
            );
            assert_eq!(view.is_login_paused(), channel == PackChannel::Dev);
            assert!(view.paused_for("page:marks").is_some());
        }
    }

    #[test]
    fn pack_and_build_thresholds_must_both_match() {
        let wire = WireClientConfig::parse_value(json!({
            "schema": 1,
            "killSwitches": [
                { "scope": "page:marks", "belowPack": 5 },
                { "scope": "vtop_login", "belowBuild": 42, "belowPack": 5 },
                { "scope": "page:exams", "belowBuild": 42 },
                { "scope": "page:attendance", "belowPack": null }
            ]
        }))
        .unwrap();
        let dismissed = BTreeMap::new();
        for build in [41, 42] {
            let rt = runtime(build, InstallChannel::Play);
            for version in [1, 4, 5, 6] {
                let view = evaluate_client_config_with_pack(&wire, &rt, version, &dismissed, NOW);
                assert_eq!(view.paused_for("page:marks").is_some(), version < 5);
                assert_eq!(view.is_login_paused(), version < 5 && build < 42);
                assert_eq!(view.paused_for("page:exams").is_some(), build < 42);
                assert!(view.paused_for("page:attendance").is_some());
                if version == 1 {
                    assert_eq!(view, evaluate_client_config(&wire, &rt, &dismissed, NOW));
                }
            }
        }
    }

    #[test]
    fn build_range_matching_and_updating_unlocks_immediately() {
        let wire = WireClientConfig::parse_value(sample_wire_json()).expect("valid wire");
        let empty = BTreeMap::new();

        // Older build 3002607 is blocked and forced to update.
        let old = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Play),
            &empty,
            NOW,
        );
        assert!(old.synced);
        assert!(old.is_login_paused());
        assert_eq!(old.notices.len(), 1);
        let update = old.update.as_ref().expect("update info");
        assert!(update.force_update);
        assert!(update.update_available);
        assert_eq!(update.update_url, DEFAULT_PLAY_URL);
        let login_pause = old.paused_for(SCOPE_VTOP_LOGIN).expect("login paused");
        assert_eq!(login_pause.fix_build, Some(3_002_700));
        assert_eq!(login_pause.update_url.as_deref(), Some(DEFAULT_PLAY_URL));

        // Updated build 3002700 unlocks immediately.
        let fixed = evaluate_client_config(
            &wire,
            &runtime(3_002_700, InstallChannel::Play),
            &empty,
            NOW,
        );
        assert!(!fixed.is_login_paused());
        assert!(fixed.paused_scopes.is_empty());
        assert!(fixed.notices.is_empty());
        let fixed_update = fixed.update.as_ref().expect("update info");
        assert!(!fixed_update.force_update);
        assert!(!fixed_update.update_available);

        // Unset build (0) fails open on build-range rules, while matching global rules.
        let mut with_global = wire.clone();
        with_global.kill_switches.push(WireKillSwitch {
            mode: ScopeMode::Paused,
            scope: page_scope("exams"),
            below_build: None,
            below_pack: None,
            channel: None,
            title: None,
            message: None,
            notice_id: None,
            expires_at: None,
        });
        with_global.notices.push(WireClientNotice {
            id: "global-info".into(),
            revision: 1,
            severity: NoticeSeverity::Info,
            title: "Global outage".into(),
            short_message: "VTOP maintenance".into(),
            body: "Details".into(),
            below_build: None,
            min_build: None,
            channels: None,
            dismissible: true,
            action_label: None,
            action_url: None,
            affected_scopes: Vec::new(),
            expires_at: None,
            updated_at: NOW,
        });
        with_global.notices.push(WireClientNotice {
            id: "min-build-only".into(),
            revision: 1,
            severity: NoticeSeverity::Info,
            title: "Newer builds only".into(),
            short_message: "Only >= 3002700".into(),
            body: "Details".into(),
            below_build: None,
            min_build: Some(3_002_700),
            channels: None,
            dismissible: true,
            action_label: None,
            action_url: None,
            affected_scopes: Vec::new(),
            expires_at: None,
            updated_at: NOW,
        });

        let zero = evaluate_client_config(
            &with_global,
            &runtime(0, InstallChannel::Debug),
            &empty,
            NOW,
        );
        assert!(!zero.is_login_paused());
        assert!(zero.is_page_paused("exams").is_some());
        assert_eq!(zero.notices.len(), 1);
        assert_eq!(zero.notices[0].id, "global-info");
        let zero_update = zero.update.as_ref().expect("update info");
        assert!(!zero_update.force_update);
        assert!(!zero_update.update_available);

        // min_build matches when build >= min_build.
        let newer = evaluate_client_config(
            &with_global,
            &runtime(3_002_700, InstallChannel::Debug),
            &empty,
            NOW,
        );
        let ids: Vec<&str> = newer.notices.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, vec!["global-info", "min-build-only"]);
    }

    #[test]
    fn expires_at_auto_expires_kill_switches_and_notices() {
        let wire = WireClientConfig::parse_value(sample_wire_json()).expect("valid wire");
        let empty = BTreeMap::new();
        let rt = runtime(3_002_607, InstallChannel::Play);

        let before = evaluate_client_config(&wire, &rt, &empty, 1_797_199_999);
        assert!(before.is_login_paused());
        assert_eq!(before.notices.len(), 1);

        let at_expiry = evaluate_client_config(&wire, &rt, &empty, 1_797_200_000);
        assert!(!at_expiry.is_login_paused());
        assert!(at_expiry.paused_scopes.is_empty());
        assert!(at_expiry.notices.is_empty());
        assert!(at_expiry.all_matching_notices.is_empty());
    }

    #[test]
    fn hierarchical_scopes_keep_vitian_backup_independent_of_vtop_all() {
        let wire = WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: NOW,
            version_policy: None,
            kill_switches: vec![
                WireKillSwitch {
                    mode: ScopeMode::Paused,
                    scope: SCOPE_VTOP_ALL.into(),
                    below_build: None,
                    below_pack: None,
                    channel: None,
                    title: Some("VTOP maintenance".into()),
                    message: Some("VTOP is down for maintenance.".into()),
                    notice_id: Some("vtop-down".into()),
                    expires_at: None,
                },
                WireKillSwitch {
                    mode: ScopeMode::Paused,
                    scope: page_scope("attendance"),
                    below_build: None,
                    below_pack: None,
                    channel: None,
                    title: Some("Attendance specific".into()),
                    message: Some("Attendance parser paused.".into()),
                    notice_id: Some("att-note".into()),
                    expires_at: None,
                },
            ],
            notices: Vec::new(),
        };

        let view = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Sideload),
            &BTreeMap::new(),
            NOW,
        );

        assert!(view.is_login_paused());
        assert!(view.is_background_sync_paused());
        assert!(view.paused_for(SCOPE_VTOP_WRITES).is_some());
        assert!(view.is_page_paused("marks").is_some());
        assert_eq!(
            view.is_page_paused("marks").expect("marks paused").scope,
            SCOPE_VTOP_ALL
        );
        // Exact page match takes precedence over vtop_all.
        assert_eq!(
            view.is_page_paused("attendance")
                .expect("attendance paused")
                .scope,
            "page:attendance"
        );
        // VITian backup stays active during a VTOP outage.
        assert!(!view.is_vitian_paused());
        assert!(view.paused_for(SCOPE_VITIAN_BACKUP).is_none());
        // Unknown non-page scope checks exact match only.
        assert!(view.paused_for("other_scope").is_none());

        // Explicitly pausing vitian_backup pauses it.
        let mut wire_vitian = wire;
        wire_vitian.kill_switches.push(WireKillSwitch {
            mode: ScopeMode::Paused,
            scope: SCOPE_VITIAN_BACKUP.into(),
            below_build: None,
            below_pack: None,
            channel: None,
            title: None,
            message: None,
            notice_id: None,
            expires_at: None,
        });
        let view_vitian = evaluate_client_config(
            &wire_vitian,
            &runtime(3_002_607, InstallChannel::Sideload),
            &BTreeMap::new(),
            NOW,
        );
        assert!(view_vitian.is_vitian_paused());
    }

    #[test]
    fn dismissal_tracks_id_and_revision_and_retains_all_matching_notices() {
        let make_wire = |rev: u32| WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: NOW,
            version_policy: None,
            kill_switches: Vec::new(),
            notices: vec![
                WireClientNotice {
                    id: "info-old".into(),
                    revision: rev,
                    severity: NoticeSeverity::Info,
                    title: "Info".into(),
                    short_message: "Short".into(),
                    body: "Body".into(),
                    dismissible: true,
                    updated_at: NOW - 10,
                    ..WireClientNotice::default()
                },
                WireClientNotice {
                    id: "warn-new".into(),
                    revision: rev,
                    severity: NoticeSeverity::Warning,
                    title: "Warning".into(),
                    short_message: "Short".into(),
                    body: "Body".into(),
                    dismissible: true,
                    updated_at: NOW,
                    ..WireClientNotice::default()
                },
                WireClientNotice {
                    id: "danger-locked".into(),
                    revision: rev,
                    severity: NoticeSeverity::Danger,
                    title: "Danger".into(),
                    short_message: "Short".into(),
                    body: "Body".into(),
                    dismissible: false,
                    updated_at: NOW - 100,
                    ..WireClientNotice::default()
                },
            ],
        };

        let rt = runtime(3_002_607, InstallChannel::Play);
        let mut dismissed = BTreeMap::new();
        dismissed.insert("warn-new".to_owned(), 1);
        dismissed.insert("danger-locked".to_owned(), 99);

        let view = evaluate_client_config(&make_wire(1), &rt, &dismissed, NOW);
        // Sorted danger > warning > info; non-dismissible danger ignores dismissal; warn-new is
        // hidden from `notices` but retained in `all_matching_notices`.
        let visible_ids: Vec<&str> = view.notices.iter().map(|n| n.id.as_str()).collect();
        let all_ids: Vec<&str> = view
            .all_matching_notices
            .iter()
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(visible_ids, vec!["danger-locked", "info-old"]);
        assert_eq!(all_ids, vec!["danger-locked", "warn-new", "info-old"]);

        // Bumping revision re-shows warn-new.
        let bumped = evaluate_client_config(&make_wire(2), &rt, &dismissed, NOW);
        let bumped_ids: Vec<&str> = bumped.notices.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(bumped_ids, vec!["danger-locked", "warn-new", "info-old"]);
    }

    #[test]
    fn channel_filtering_and_https_url_sanitization() {
        let wire = WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: NOW,
            version_policy: Some(WireVersionPolicy {
                min_build: None,
                latest_build: Some(3_002_700),
                latest_version: Some("3.2.7".into()),
                allow_offline_read: true,
                play_url: Some("https://play.google.com/custom".into()),
                sideload_url: Some("http://insecure.example/apk".into()),
                notice_id: None,
                note: None,
            }),
            kill_switches: Vec::new(),
            notices: vec![
                WireClientNotice {
                    id: "play-only".into(),
                    revision: 1,
                    severity: NoticeSeverity::Info,
                    title: "Play notice".into(),
                    short_message: "For Play".into(),
                    body: "Body".into(),
                    channels: Some(vec![InstallChannel::Play]),
                    action_label: Some("Open".into()),
                    action_url: Some("https://vmate.aster0.dev/status".into()),
                    updated_at: NOW,
                    ..WireClientNotice::default()
                },
                WireClientNotice {
                    id: "sideload-only".into(),
                    revision: 1,
                    severity: NoticeSeverity::Info,
                    title: "Sideload notice".into(),
                    short_message: "For sideload".into(),
                    body: "Body".into(),
                    channels: Some(vec![InstallChannel::Sideload]),
                    action_label: Some("Bad".into()),
                    action_url: Some("javascript:alert(1)".into()),
                    updated_at: NOW,
                    ..WireClientNotice::default()
                },
                WireClientNotice {
                    id: "all-channels".into(),
                    revision: 1,
                    severity: NoticeSeverity::Info,
                    title: "All".into(),
                    short_message: "Everyone".into(),
                    body: "Body".into(),
                    channels: Some(Vec::new()),
                    updated_at: NOW - 1,
                    ..WireClientNotice::default()
                },
            ],
        };

        let play_view = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Play),
            &BTreeMap::new(),
            NOW,
        );
        assert_eq!(
            play_view.update.as_ref().expect("update").update_url,
            "https://play.google.com/custom"
        );
        let play_ids: Vec<&str> = play_view.notices.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(play_ids, vec!["play-only", "all-channels"]);
        assert_eq!(
            play_view.notices[0].action_url.as_deref(),
            Some("https://vmate.aster0.dev/status")
        );

        let sideload_view = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Sideload),
            &BTreeMap::new(),
            NOW,
        );
        // Insecure http:// sideload_url falls back to DEFAULT_SIDELOAD_URL.
        assert_eq!(
            sideload_view.update.as_ref().expect("update").update_url,
            DEFAULT_SIDELOAD_URL
        );
        let sideload_ids: Vec<&str> = sideload_view
            .notices
            .iter()
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(sideload_ids, vec!["sideload-only", "all-channels"]);
        assert_eq!(sideload_view.notices[0].action_url, None);

        let debug_view = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Debug),
            &BTreeMap::new(),
            NOW,
        );
        assert_eq!(
            debug_view.update.as_ref().expect("update").update_url,
            DEFAULT_SIDELOAD_URL
        );
        let debug_ids: Vec<&str> = debug_view.notices.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(debug_ids, vec!["all-channels"]);
    }

    #[test]
    fn fallback_copy_and_previews_never_mention_cache() {
        let wire = WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: NOW,
            version_policy: None,
            kill_switches: vec![
                WireKillSwitch {
                    mode: ScopeMode::Paused,
                    scope: SCOPE_VTOP_LOGIN.into(),
                    below_build: Some(3_002_700),
                    ..WireKillSwitch::default()
                },
                WireKillSwitch {
                    mode: ScopeMode::Paused,
                    scope: page_scope("marks"),
                    below_build: None,
                    ..WireKillSwitch::default()
                },
            ],
            notices: Vec::new(),
        };
        let rt = runtime(3_002_607, InstallChannel::Play);
        let view = evaluate_client_config(&wire, &rt, &BTreeMap::new(), NOW);
        assert_eq!(view.paused_scopes.len(), 2);
        for paused in &view.paused_scopes {
            assert!(!paused.title.is_empty());
            assert!(!paused.message.is_empty());
            assert!(!paused.title.to_lowercase().contains("cache"));
            assert!(!paused.message.to_lowercase().contains("cache"));
        }

        for kind in [
            ConfigPreviewKind::Off,
            ConfigPreviewKind::LoginPaused,
            ConfigPreviewKind::VtopNotice,
            ConfigPreviewKind::AttendancePaused,
            ConfigPreviewKind::UpdatePill,
            ConfigPreviewKind::ForceUpdate,
        ] {
            let preview = client_config_preview(kind, &rt, NOW);
            for notice in &preview.all_matching_notices {
                assert!(!notice.title.to_lowercase().contains("cache"));
                assert!(!notice.short_message.to_lowercase().contains("cache"));
                assert!(!notice.body.to_lowercase().contains("cache"));
            }
            for paused in &preview.paused_scopes {
                assert!(!paused.title.to_lowercase().contains("cache"));
                assert!(!paused.message.to_lowercase().contains("cache"));
            }
        }

        assert!(!client_config_preview(ConfigPreviewKind::Off, &rt, NOW).synced);
        assert!(client_config_preview(ConfigPreviewKind::LoginPaused, &rt, NOW).is_login_paused());
        assert_eq!(
            client_config_preview(ConfigPreviewKind::VtopNotice, &rt, NOW)
                .notices
                .len(),
            1
        );
        assert!(
            client_config_preview(ConfigPreviewKind::AttendancePaused, &rt, NOW)
                .is_page_paused("attendance")
                .is_some()
        );
        let pill = client_config_preview(ConfigPreviewKind::UpdatePill, &rt, NOW)
            .update
            .expect("update pill");
        assert!(pill.update_available && !pill.force_update);
        let forced = client_config_preview(ConfigPreviewKind::ForceUpdate, &rt, NOW);
        assert!(forced.update.as_ref().expect("force update").force_update);
        assert!(forced.is_login_paused());
        assert!(!forced.is_vitian_paused());
    }

    #[test]
    fn fix_action_eta_empty_notice_filter_and_scoped_labels() {
        let mut wire = WireClientConfig {
            schema: CLIENT_CONFIG_SCHEMA,
            script_pack: None,
            script_packs: BTreeMap::new(),
            updated_at: NOW,
            version_policy: Some(WireVersionPolicy {
                latest_build: Some(3_002_700),
                latest_version: Some("3.2.9".into()),
                ..WireVersionPolicy::default()
            }),
            kill_switches: vec![
                // Maintenance pause (no below_build): MUST get Wait even though update_available is true!
                WireKillSwitch {
                    mode: ScopeMode::Paused,
                    scope: page_scope("attendance"),
                    below_build: None,
                    below_pack: None,
                    channel: None,
                    title: None,
                    message: None,
                    notice_id: None,
                    expires_at: Some(NOW + 3_600),
                },
                // Build-gated pause: MUST get Update.
                WireKillSwitch {
                    mode: ScopeMode::Paused,
                    scope: page_scope("marks"),
                    below_build: Some(3_002_700),
                    below_pack: None,
                    channel: None,
                    title: None,
                    message: None,
                    notice_id: Some("marks-note".into()),
                    expires_at: Some(NOW + 90 * 3_600), // > 48h -> no ETA
                },
            ],
            notices: vec![
                // Blank title is dropped; title-only notice keeps its title and falls back short_message to body.
                WireClientNotice {
                    id: "blank-title".into(),
                    title: "   ".into(),
                    short_message: "Hi".into(),
                    ..WireClientNotice::default()
                },
                WireClientNotice {
                    id: "title-only".into(),
                    title: "Heads up".into(),
                    short_message: "".into(),
                    body: "Fallback summary".into(),
                    updated_at: NOW - 10,
                    ..WireClientNotice::default()
                },
                // Unrelated INFO notice must NOT inherit attendance/marks paused scopes.
                WireClientNotice {
                    id: "info-only".into(),
                    severity: NoticeSeverity::Info,
                    title: "Exam schedule published".into(),
                    short_message: "Fall FAT dates are live.".into(),
                    action_label: Some("View PDF".into()),
                    action_url: Some("https://vmate.aster0.dev/exams".into()),
                    updated_at: NOW,
                    ..WireClientNotice::default()
                },
                WireClientNotice {
                    id: "marks-note".into(),
                    severity: NoticeSeverity::Warning,
                    title: "Marks layout changed".into(),
                    short_message: "Update to refresh marks.".into(),
                    below_build: Some(3_002_700),
                    updated_at: NOW,
                    ..WireClientNotice::default()
                },
            ],
        };

        let view = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Play),
            &BTreeMap::new(),
            NOW,
        );
        assert_eq!(view.update_button_label, "Update on Google Play");

        let att = view
            .is_page_paused("attendance")
            .expect("attendance paused");
        assert_eq!(att.label, "Attendance");
        assert_eq!(att.title, "Attendance paused for maintenance");
        assert_eq!(att.fix_action, StatusFixAction::Wait);
        assert!(
            att.eta_short
                .as_deref()
                .is_some_and(|s| s.starts_with("Back ~"))
        );
        assert!(
            att.eta_detail
                .as_deref()
                .is_some_and(|s| s.starts_with("Expected back"))
        );
        assert!(att.is_vtop_scope);

        let marks = view.is_page_paused("marks").expect("marks paused");
        assert_eq!(marks.title, "Marks needs an update");
        assert!(matches!(marks.fix_action, StatusFixAction::Update { .. }));
        assert_eq!(marks.eta_short, None);

        // Blank-title notice dropped; marks-note, info-only, and title-only remain.
        let ids: Vec<&str> = view.notices.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, vec!["marks-note", "info-only", "title-only"]);
        assert_eq!(
            view.notice_by_id("title-only")
                .expect("title-only")
                .short_message,
            "Fallback summary"
        );
        assert!(view.page_pauses.iter().any(|p| p.route_id == "attendance"));
        assert!(view.page_pauses.iter().any(|p| p.route_id == "marks"));

        let info = view.notice_by_id("info-only").expect("info notice");
        assert!(info.affected_scope_labels.is_empty());
        assert!(!info.is_vtop_scope);
        assert!(matches!(
            info.fix_action,
            StatusFixAction::Link { ref label, .. } if label == "View PDF"
        ));

        let marks_note = view.notice_by_id("marks-note").expect("marks note");
        assert_eq!(marks_note.affected_scope_labels, vec!["Marks"]);
        assert!(marks_note.is_vtop_scope);
        assert!(matches!(
            marks_note.fix_action,
            StatusFixAction::Update { .. }
        ));

        // Sideload channel formats APK button label with version.
        wire.kill_switches.clear();
        let sideload = evaluate_client_config(
            &wire,
            &runtime(3_002_607, InstallChannel::Sideload),
            &BTreeMap::new(),
            NOW,
        );
        assert_eq!(sideload.update_button_label, "Download v3.2.9 APK");
        assert_eq!(route_to_scope("attendance"), Some("page:attendance"));
        assert_eq!(route_to_scope("unknown"), None);
    }
}
