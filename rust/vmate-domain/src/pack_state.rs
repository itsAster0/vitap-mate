//! Pure A/B script pack policy. The host verifies archives and persists transitions atomically.

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PackChannel {
    #[default]
    Stable,
    Preview,
    Dev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackHealth {
    Confirmed,
    Pending { attempts: u8 },
    RolledBack,
    SafeMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRollback {
    pub from_version: u32,
    pub from_sha256: String,
    pub reason: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AccountPackPin {
    pub channel: PackChannel,
    pub version: u32,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PackAssignment {
    pub pack_channel: PackChannel,
    pub pack_pin: Option<AccountPackPin>,
}

impl PackAssignment {
    pub fn channel(&self) -> PackChannel {
        self.pack_pin
            .as_ref()
            .map_or(self.pack_channel, |pin| pin.channel)
    }

    pub fn accepts(&self, channel: PackChannel, sha256: &str) -> bool {
        self.channel() == channel
            && self
                .pack_pin
                .as_ref()
                .is_none_or(|pin| pin.sha256 == sha256)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackErrorPhase {
    Compile,
    Init,
    View,
    Update,
    Parse,
    Diff,
    Theme,
    Lower,
    Budget,
    Oom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackErrorKind {
    LuaError,
    PropError,
    BudgetExceeded,
    Oom,
    ParseError,
    IrLimit,
    Timeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PackSlotKind {
    Embedded,
    SlotA,
    SlotB,
    DevOverride,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PackHealthKind {
    Confirmed,
    Pending,
    RolledBack,
    SafeMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackErrorRecord {
    pub entry: String,
    pub phase: PackErrorPhase,
    pub error_kind: PackErrorKind,
    pub message: String,
    pub count: u32,
    pub quarantined: bool,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PackErrorSummary {
    pub entry: String,
    pub phase: String,
    pub error_kind: String,
    pub message: String,
    pub count: u32,
    pub quarantined: bool,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PackSlotSummary {
    pub slot: PackSlotKind,
    pub occupied: bool,
    pub active: bool,
    pub confirmed_fallback: bool,
    pub is_factory: bool,
    pub channel: PackChannel,
    pub version: u32,
    pub sha256: String,
    pub content_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PackRollbackSummary {
    pub from_version: u32,
    pub from_sha256: String,
    pub reason: String,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ScriptPackDetails {
    pub active_channel: PackChannel,
    pub selected_channel: PackChannel,
    pub allowed_channels: Vec<PackChannel>,
    pub pinned_sha256: Option<String>,
    pub install_hash: Option<String>,
    pub install_hash_linked: bool,
    pub active_slot: PackSlotKind,
    pub confirmed_fallback_slot: Option<PackSlotKind>,
    pub health: PackHealthKind,
    pub pending_attempts: u32,
    pub safe_mode: bool,
    pub active_version: u32,
    pub active_api: u32,
    pub engine_version: u32,
    pub active_sha256: String,
    pub active_content_sha256: String,
    pub slots: Vec<PackSlotSummary>,
    pub quarantined_entries: Vec<String>,
    pub last_rollback: Option<PackRollbackSummary>,
    pub recent_errors: Vec<PackErrorSummary>,
}

pub const PACK_STATE_SCHEMA: u8 = 1;
pub const MAX_QUARANTINED: usize = 16;
pub const MAX_PENDING_BOOT_ATTEMPTS: u8 = 2;
pub const MAX_ARCHIVE_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_ARCHIVE_FILES: usize = 256;
pub const MAX_ARCHIVE_FILE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotId {
    /// Persisted name for the app bundle, before seeding a slot or while in safe mode.
    Embedded,
    A,
    B,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotMeta {
    #[serde(default)]
    pub channel: PackChannel,
    pub version: u32,
    pub api: u32,
    pub sha256: String,
    pub installed_at_ms: i64,
    #[serde(default)]
    pub factory: bool,
}

impl SlotMeta {
    fn superseded_by(&self, embedded: &SlotMeta) -> bool {
        self.version < embedded.version
            || ((self.factory || (self.installed_at_ms == 0 && self.version == embedded.version))
                && self.sha256 != embedded.sha256)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotHealth {
    Confirmed,
    Pending { boot_attempts: u8, fallback: SlotId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackState {
    pub schema: u8,
    pub active: SlotId,
    pub health: SlotHealth,
    pub slot_a: Option<SlotMeta>,
    pub slot_b: Option<SlotMeta>,
    /// Whole archives rejected by boot recovery.
    pub quarantined: Vec<String>,
    /// Paths in the current OTA archive only.
    #[serde(default)]
    pub quarantined_entries: Vec<String>,
    #[serde(default)]
    pub confirmed_fallback: Option<SlotId>,
    pub safe_mode: bool,
    #[serde(default)]
    pub last_rollback: Option<LastRollback>,
    #[serde(default)]
    pub rolled_back: bool,
}

impl Default for PackState {
    fn default() -> Self {
        Self {
            schema: PACK_STATE_SCHEMA,
            active: SlotId::Embedded,
            health: SlotHealth::Confirmed,
            slot_a: None,
            slot_b: None,
            quarantined: Vec::new(),
            quarantined_entries: Vec::new(),
            confirmed_fallback: None,
            safe_mode: false,
            last_rollback: None,
            rolled_back: false,
        }
    }
}

/// Verify the signature over the original manifest bytes before trusting these fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackManifest {
    pub channel: PackChannel,
    pub schema: u8,
    pub pack_id: String,
    pub version: u32,
    pub api: u32,
    pub min_engine: u32,
    pub max_engine: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<String>,
    pub archive_sha256: String,
    pub archive_bytes: u64,
    pub key_id: String,
    pub published_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackAdvertisement {
    #[serde(default)]
    pub channel: PackChannel,
    pub version: u32,
    pub api: u32,
    pub min_engine: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_sha256: Option<String>,
    pub archive_sha256: String,
    pub archive_bytes: u64,
    pub url: String,
    pub manifest_json: String,
    pub signature_b64: String,
    pub rollout_pct: u8,
    pub pinned_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PackStatusView {
    pub active_slot: String,
    pub version: u32,
    pub sha256_short: String,
    pub health_label: String,
    pub quarantined_count: u32,
    pub safe_mode: bool,
}

impl PackState {
    pub fn from_json_or_default(json: &str) -> Self {
        match serde_json::from_str::<Self>(json) {
            Ok(state)
                if state.schema == PACK_STATE_SCHEMA
                    && state.quarantined.len() <= MAX_QUARANTINED =>
            {
                state
            }
            _ => Self::default(),
        }
    }

    pub fn ota_meta(&self, slot: SlotId) -> Option<&SlotMeta> {
        match slot {
            SlotId::Embedded => None,
            SlotId::A => self.slot_a.as_ref(),
            SlotId::B => self.slot_b.as_ref(),
        }
    }

    /// Also used for the settings snapshot, which must not arm a boot attempt.
    pub fn discard_superseded(&mut self, embedded: &SlotMeta) {
        for slot in [&mut self.slot_a, &mut self.slot_b] {
            if slot.as_ref().is_some_and(|m| m.superseded_by(embedded)) {
                *slot = None;
            }
        }
        if self
            .confirmed_fallback
            .is_some_and(|slot| slot != SlotId::Embedded && self.ota_meta(slot).is_none())
        {
            self.confirmed_fallback = None;
        }
    }

    fn usable_slot(&self, slot: SlotId, embedded: &SlotMeta) -> SlotId {
        match self.ota_meta(slot) {
            Some(meta)
                if !meta.superseded_by(embedded) && !self.quarantined.contains(&meta.sha256) =>
            {
                slot
            }
            _ => SlotId::Embedded,
        }
    }

    pub fn pack_health(&self) -> PackHealth {
        if self.safe_mode {
            PackHealth::SafeMode
        } else if let SlotHealth::Pending { boot_attempts, .. } = self.health {
            PackHealth::Pending {
                attempts: boot_attempts,
            }
        } else if self.rolled_back {
            PackHealth::RolledBack
        } else {
            PackHealth::Confirmed
        }
    }

    pub fn status_view(&self, embedded: &SlotMeta) -> PackStatusView {
        let slot = if self.safe_mode {
            SlotId::Embedded
        } else {
            self.usable_slot(self.active, embedded)
        };
        let meta = self.ota_meta(slot).unwrap_or(embedded);
        let health_label = match (slot, self.health) {
            (SlotId::Embedded, _) | (_, SlotHealth::Confirmed) => "Confirmed".to_owned(),
            (_, SlotHealth::Pending { boot_attempts, .. }) => format!("Pending ({boot_attempts})"),
        };
        PackStatusView {
            active_slot: format!("{slot:?}"),
            version: meta.version,
            sha256_short: meta.sha256.chars().take(12).collect(),
            health_label,
            quarantined_count: (self.quarantined.len() + self.quarantined_entries.len()) as u32,
            safe_mode: self.safe_mode,
        }
    }

    fn rollback(&mut self, failed_sha256: &str, fallback: SlotId, embedded: &SlotMeta) -> SlotId {
        self.rolled_back = true;
        self.quarantined_entries.clear();
        self.confirmed_fallback = None;
        self.quarantined.retain(|sha| sha != failed_sha256);
        self.quarantined.push(failed_sha256.to_owned());
        let excess = self.quarantined.len().saturating_sub(MAX_QUARANTINED);
        self.quarantined.drain(..excess);
        self.active = self.usable_slot(fallback, embedded);
        self.health = SlotHealth::Confirmed;
        self.active
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootOutcome {
    Ready { slot: SlotId },
    ArmedPending { slot: SlotId, attempt: u8 },
    RolledBack { failed_sha256: String, to: SlotId },
}

/// Persist an armed attempt before starting the VM so a process crash consumes one attempt.
pub fn on_boot(mut state: PackState, embedded: &SlotMeta) -> (PackState, BootOutcome) {
    if state.safe_mode {
        return (
            state,
            BootOutcome::Ready {
                slot: SlotId::Embedded,
            },
        );
    }
    state.discard_superseded(embedded);
    let slot = state.usable_slot(state.active, embedded);
    if slot == SlotId::Embedded {
        match state.active {
            SlotId::A => state.slot_a = None,
            SlotId::B => state.slot_b = None,
            SlotId::Embedded => {}
        }
        state.active = slot;
        state.quarantined_entries.clear();
        state.confirmed_fallback = None;
        state.health = SlotHealth::Confirmed;
    }
    let outcome = match state.health {
        SlotHealth::Confirmed => BootOutcome::Ready { slot },
        SlotHealth::Pending {
            boot_attempts,
            fallback,
        } if boot_attempts >= MAX_PENDING_BOOT_ATTEMPTS => {
            let failed_sha256 = state.ota_meta(slot).unwrap_or(embedded).sha256.clone();
            let to = state.rollback(&failed_sha256, fallback, embedded);
            BootOutcome::RolledBack { failed_sha256, to }
        }
        SlotHealth::Pending {
            boot_attempts,
            fallback,
        } => {
            let attempt = boot_attempts + 1;
            state.health = SlotHealth::Pending {
                boot_attempts: attempt,
                fallback,
            };
            BootOutcome::ArmedPending { slot, attempt }
        }
    };
    (state, outcome)
}

pub fn on_healthy_run(mut state: PackState) -> (PackState, bool) {
    // A successful embedded run in safe mode proves nothing about a suspended OTA pack.
    let changed = !state.safe_mode && matches!(state.health, SlotHealth::Pending { .. });
    if changed {
        state.health = SlotHealth::Confirmed;
    }
    (state, changed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackOutcome {
    RolledBack {
        failed_sha256: String,
        to: SlotId,
    },
    EnteredSafeMode,
    /// The embedded VM itself failed. Stop retrying and leave native recovery available.
    Stop,
}

pub fn on_fatal_runtime_error(
    mut state: PackState,
    embedded: &SlotMeta,
) -> (PackState, RollbackOutcome) {
    if state.safe_mode
        || state.active == SlotId::Embedded
        || state
            .ota_meta(state.active)
            .is_some_and(|m| m.sha256 == embedded.sha256)
    {
        return (enter_safe_mode(state), RollbackOutcome::Stop);
    }
    if let SlotHealth::Pending { fallback, .. } = state.health
        && let Some(meta) = state.ota_meta(state.active)
    {
        let failed_sha256 = meta.sha256.clone();
        let to = state.rollback(&failed_sha256, fallback, embedded);
        return (state, RollbackOutcome::RolledBack { failed_sha256, to });
    }
    (enter_safe_mode(state), RollbackOutcome::EnteredSafeMode)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    IncompatibleApi,
    EngineTooOld,
    ArchiveTooLarge,
    Quarantined,
    AlreadyActive,
    BelowEmbedded,
    NotNewer,
    Superseded,
    OutsideRollout,
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagePlan {
    Skip(SkipReason),
    Stage { target_slot: SlotId },
}

/// FNV-1a over UTF-8 installation ID followed by the four little-endian version bytes.
pub fn rollout_bucket(install_id: &str, version: u32) -> u8 {
    let hash = install_id
        .bytes()
        .chain(version.to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    (hash % 100) as u8
}

pub fn plan_ota_stage(
    state: &PackState,
    ad: &PackAdvertisement,
    embedded: &SlotMeta,
    engine_api: u32,
    engine_version: u32,
    install_id: &str,
) -> StagePlan {
    let active = state.ota_meta(state.active).unwrap_or(embedded);
    let reason = if ad.api != engine_api {
        SkipReason::IncompatibleApi
    } else if ad.min_engine > engine_version {
        SkipReason::EngineTooOld
    } else if ad.archive_bytes > MAX_ARCHIVE_BYTES {
        SkipReason::ArchiveTooLarge
    } else if state.quarantined.contains(&ad.archive_sha256) {
        SkipReason::Quarantined
    } else if ad.archive_sha256 == active.sha256 && ad.channel == active.channel {
        SkipReason::AlreadyActive
    } else if matches!(state.health, SlotHealth::Pending { .. }) {
        SkipReason::Pending
    } else if ad.version < embedded.version {
        SkipReason::BelowEmbedded
    } else if ad.channel == active.channel
        && ad.version <= active.version
        && ad.pinned_sha256.as_ref() != Some(&ad.archive_sha256)
    {
        SkipReason::NotNewer
    } else if rollout_bucket(install_id, ad.version) >= ad.rollout_pct {
        SkipReason::OutsideRollout
    } else {
        let target_slot = match state.active {
            SlotId::Embedded | SlotId::B => SlotId::A,
            SlotId::A => SlotId::B,
        };
        return StagePlan::Stage { target_slot };
    };
    StagePlan::Skip(reason)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackTransitionError {
    EmbeddedSlot,
    ActiveSlot,
    Pending,
    SlotUnavailable,
}

pub fn switch_active_slot(
    mut state: PackState,
    target: SlotId,
    embedded: &SlotMeta,
) -> Result<PackState, PackTransitionError> {
    if target == SlotId::Embedded {
        return Err(PackTransitionError::EmbeddedSlot);
    }
    if !state.safe_mode && target == state.active {
        return Err(PackTransitionError::ActiveSlot);
    }
    if state.usable_slot(target, embedded) != target {
        return Err(PackTransitionError::SlotUnavailable);
    }
    state.safe_mode = false;
    state.rolled_back = false;
    state.quarantined_entries.clear();
    state.confirmed_fallback = None;
    state.active = target;
    state.health = SlotHealth::Confirmed;
    Ok(state)
}

pub fn activate_staged(
    mut state: PackState,
    target_slot: SlotId,
    meta: SlotMeta,
    embedded: &SlotMeta,
) -> Result<PackState, PackTransitionError> {
    let previous = state
        .ota_meta(state.active)
        .unwrap_or(embedded)
        .version
        .max(embedded.version);
    if meta.version > previous {
        state.safe_mode = false;
    }
    match target_slot {
        SlotId::Embedded => return Err(PackTransitionError::EmbeddedSlot),
        slot if slot == state.active => return Err(PackTransitionError::ActiveSlot),
        _ if matches!(state.health, SlotHealth::Pending { .. }) => {
            return Err(PackTransitionError::Pending);
        }
        SlotId::A => state.slot_a = Some(meta),
        SlotId::B => state.slot_b = Some(meta),
    }
    state.health = SlotHealth::Pending {
        boot_attempts: 0,
        fallback: state.active,
    };
    state.rolled_back = false;
    state.quarantined_entries.clear();
    state.confirmed_fallback = Some(state.active);
    state.active = target_slot;
    Ok(state)
}

pub fn enter_safe_mode(mut state: PackState) -> PackState {
    state.safe_mode = true;
    state
}

pub fn exit_safe_mode(mut state: PackState) -> PackState {
    state.safe_mode = false;
    state
}

/// A switch without a pack threshold remains in force regardless of the installed pack.
pub fn kill_switch_blocked(below_pack: Option<u32>, active_version: u32) -> bool {
    below_pack.is_none_or(|threshold| active_version < threshold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn meta(version: u32) -> SlotMeta {
        SlotMeta {
            channel: PackChannel::Stable,
            version,
            api: 0,
            sha256: format!("{version:064x}"),
            installed_at_ms: 100,
            factory: false,
        }
    }

    fn ad(version: u32) -> PackAdvertisement {
        PackAdvertisement {
            channel: PackChannel::Stable,
            version,
            api: 0,
            min_engine: 1,
            content_sha256: None,
            archive_sha256: meta(version).sha256,
            archive_bytes: MAX_ARCHIVE_BYTES,
            url: "https://example.com/pack".into(),
            manifest_json: "{}".into(),
            signature_b64: String::new(),
            rollout_pct: 100,
            pinned_sha256: None,
        }
    }

    fn plan(state: &PackState, ad: &PackAdvertisement) -> StagePlan {
        plan_ota_stage(state, ad, &meta(1), 0, 1, "install")
    }

    fn pending() -> PackState {
        activate_staged(PackState::default(), SlotId::A, meta(2), &meta(1)).unwrap()
    }

    #[test]
    fn third_pack_cannot_displace_the_confirmed_fallback() {
        let confirmed = on_healthy_run(pending()).0;
        let b = activate_staged(confirmed, SlotId::B, meta(3), &meta(1)).unwrap();
        assert_eq!(plan(&b, &ad(4)), StagePlan::Skip(SkipReason::Pending));
        assert_eq!(
            activate_staged(b.clone(), SlotId::A, meta(4), &meta(1)),
            Err(PackTransitionError::Pending)
        );
        let (restored, _) = on_fatal_runtime_error(b, &meta(1));
        assert_eq!(restored.active, SlotId::A);
        assert_eq!(restored.slot_a, Some(meta(2)));
        assert_eq!(restored.pack_health(), PackHealth::RolledBack);
    }

    #[test]
    fn state_round_trips_and_bad_storage_recovers() {
        let state = enter_safe_mode(pending());
        let saved = serde_json::to_string(&state).unwrap();
        assert_eq!(PackState::from_json_or_default(&saved), state);
        let mut invalid = state;
        invalid.schema += 1;
        for json in [
            "",
            "{",
            "null",
            "{}",
            &serde_json::to_string(&invalid).unwrap(),
        ] {
            assert_eq!(PackState::from_json_or_default(json), PackState::default());
        }
    }

    #[test]
    fn wire_payloads_round_trip() {
        let manifest = PackManifest {
            channel: PackChannel::Stable,
            schema: 1,
            pack_id: "vitapmate.core".into(),
            version: 2,
            api: 0,
            min_engine: 1,
            max_engine: None,
            content_sha256: None,
            archive_sha256: meta(2).sha256,
            archive_bytes: MAX_ARCHIVE_BYTES,
            key_id: "test".into(),
            published_at: 10,
        };
        let mut advertised = ad(2);
        advertised.manifest_json = serde_json::to_string(&manifest).unwrap();
        let wire = serde_json::to_value(&advertised).unwrap();
        assert_eq!(wire["archiveSha256"], manifest.archive_sha256);
        let parsed: PackAdvertisement = serde_json::from_value(wire).unwrap();
        assert_eq!(parsed, advertised);
        assert_eq!(
            serde_json::from_str::<PackManifest>(&parsed.manifest_json).unwrap(),
            manifest
        );
    }

    #[test]
    fn two_failed_boots_restore_the_confirmed_slot_and_quarantine_fifo() {
        let embedded = meta(1);
        let (mut state, changed) = on_healthy_run(pending());
        assert!(changed);
        assert!(!on_healthy_run(state.clone()).1);
        for version in 3..=21 {
            state = activate_staged(state, SlotId::B, meta(version), &meta(1)).unwrap();
            for attempt in 1..=2 {
                let (armed, outcome) = on_boot(state, &embedded);
                assert_eq!(
                    outcome,
                    BootOutcome::ArmedPending {
                        slot: SlotId::B,
                        attempt
                    }
                );
                state = PackState::from_json_or_default(&serde_json::to_string(&armed).unwrap());
            }
            let (back, outcome) = on_boot(state, &embedded);
            assert_eq!(
                outcome,
                BootOutcome::RolledBack {
                    failed_sha256: meta(version).sha256,
                    to: SlotId::A
                }
            );
            assert_eq!(back.active, SlotId::A);
            assert_eq!(back.health, SlotHealth::Confirmed);
            assert_eq!(
                plan(&back, &ad(version)),
                StagePlan::Skip(SkipReason::Quarantined)
            );
            state = back;
        }
        assert_eq!(state.quarantined.len(), MAX_QUARANTINED);
        assert_eq!(
            state.quarantined,
            (6..=21).map(|v| meta(v).sha256).collect::<Vec<_>>()
        );
    }

    #[test]
    fn bundled_upgrade_supersedes_every_channel_and_its_pinned_fallback() {
        for channel in [PackChannel::Stable, PackChannel::Preview, PackChannel::Dev] {
            let old = SlotMeta { channel, ..meta(5) };
            let state = PackState {
                slot_a: Some(old),
                slot_b: Some(meta(4)),
                ..pending()
            };
            let (next, _) = on_boot(state, &meta(6));
            assert_eq!(next, PackState::default());
            let mut candidate = ad(5);
            candidate.channel = channel;
            candidate.pinned_sha256 = Some(candidate.archive_sha256.clone());
            assert_eq!(
                plan_ota_stage(&next, &candidate, &meta(6), 0, 1, "id"),
                StagePlan::Skip(SkipReason::BelowEmbedded)
            );
        }
    }

    #[test]
    fn upgrade_or_missing_slot_promotes_embedded_without_forgetting_quarantine() {
        for slot_a in [Some(meta(2)), None] {
            let state = PackState {
                slot_a,
                quarantined: vec![meta(4).sha256],
                ..pending()
            };
            let (next, outcome) = on_boot(state, &meta(3));
            assert_eq!(
                outcome,
                BootOutcome::Ready {
                    slot: SlotId::Embedded
                }
            );
            assert_eq!(
                next,
                PackState {
                    quarantined: vec![meta(4).sha256],
                    ..PackState::default()
                }
            );
        }
    }

    #[test]
    fn fatal_pending_rollback_checks_fallback_and_stops_after_embedded_failure() {
        for slot_a in [Some(meta(2)), None, Some(meta(4))] {
            let state = PackState {
                active: SlotId::A,
                slot_a,
                ..PackState::default()
            };
            let state = activate_staged(state, SlotId::B, meta(4), &meta(1)).unwrap();
            let (back, result) = on_fatal_runtime_error(state, &meta(3));
            assert_eq!(
                result,
                RollbackOutcome::RolledBack {
                    failed_sha256: meta(4).sha256,
                    to: SlotId::Embedded
                }
            );
            assert_eq!(back.quarantined, vec![meta(4).sha256]);
            let (stopped, result) = on_fatal_runtime_error(back, &meta(3));
            assert_eq!(result, RollbackOutcome::Stop);
            assert!(stopped.safe_mode);
            assert_eq!(
                on_fatal_runtime_error(stopped.clone(), &meta(3)),
                (stopped, RollbackOutcome::Stop)
            );
        }
    }

    #[test]
    fn safe_mode_suspends_pending_attempts_and_health_confirmation() {
        let safe = enter_safe_mode(pending());
        let embedded = meta(1);
        assert_eq!(
            on_boot(safe.clone(), &embedded),
            (
                safe.clone(),
                BootOutcome::Ready {
                    slot: SlotId::Embedded
                }
            )
        );
        assert_eq!(on_healthy_run(safe.clone()), (safe.clone(), false));
        let view = safe.status_view(&embedded);
        assert_eq!(view.active_slot, "Embedded");
        assert_eq!(view.version, embedded.version);
        assert_eq!(view.sha256_short.len(), 12);
        assert!(view.safe_mode);
        assert_eq!(exit_safe_mode(safe), pending());
        let (confirmed, _) = on_healthy_run(pending());
        let (safe, outcome) = on_fatal_runtime_error(confirmed, &embedded);
        assert_eq!(outcome, RollbackOutcome::EnteredSafeMode);
        assert!(safe.safe_mode);
        assert_eq!(
            on_fatal_runtime_error(safe, &embedded).1,
            RollbackOutcome::Stop
        );
    }

    #[test]
    fn activation_protects_active_and_embedded_and_only_upgrades_leave_safe_mode() {
        let safe = enter_safe_mode(PackState::default());
        assert!(
            activate_staged(safe.clone(), SlotId::A, meta(6), &meta(6))
                .unwrap()
                .safe_mode
        );
        let active = activate_staged(safe, SlotId::A, meta(2), &meta(1)).unwrap();
        assert_eq!(active, pending());
        assert_eq!(
            activate_staged(active.clone(), SlotId::Embedded, meta(3), &meta(1)),
            Err(PackTransitionError::EmbeddedSlot)
        );
        assert_eq!(
            activate_staged(active.clone(), SlotId::A, meta(3), &meta(1)),
            Err(PackTransitionError::ActiveSlot)
        );
        let safe = enter_safe_mode(on_healthy_run(active).0);
        for version in 1..=3 {
            let next = activate_staged(safe.clone(), SlotId::B, meta(version), &meta(1)).unwrap();
            assert_eq!(next.safe_mode, version <= 2);
            assert_eq!(next.slot_a, safe.slot_a);
            assert_eq!(
                next.health,
                SlotHealth::Pending {
                    boot_attempts: 0,
                    fallback: SlotId::A
                }
            );
        }
    }

    #[test]
    fn pinned_downgrade_only_bypasses_monotonicity() {
        let (mut state, _) = on_healthy_run(pending());
        let mut candidate = ad(1);
        candidate.pinned_sha256 = Some(meta(3).sha256);
        assert_eq!(
            plan(&state, &candidate),
            StagePlan::Skip(SkipReason::NotNewer)
        );
        candidate.pinned_sha256 = Some(candidate.archive_sha256.clone());
        assert_eq!(
            plan(&state, &candidate),
            StagePlan::Stage {
                target_slot: SlotId::B
            }
        );
        candidate.version = 0;
        assert_eq!(
            plan(&state, &candidate),
            StagePlan::Skip(SkipReason::BelowEmbedded)
        );
        candidate.version = 1;
        state.quarantined.push(candidate.archive_sha256.clone());
        assert_eq!(
            plan(&state, &candidate),
            StagePlan::Skip(SkipReason::Quarantined)
        );
    }

    #[test]
    fn incompatible_oversized_or_active_ads_are_skipped() {
        let state = PackState::default();
        for (candidate, reason) in [
            (
                PackAdvertisement { api: 1, ..ad(2) },
                SkipReason::IncompatibleApi,
            ),
            (
                PackAdvertisement {
                    min_engine: 2,
                    ..ad(2)
                },
                SkipReason::EngineTooOld,
            ),
            (
                PackAdvertisement {
                    archive_bytes: MAX_ARCHIVE_BYTES + 1,
                    ..ad(2)
                },
                SkipReason::ArchiveTooLarge,
            ),
            (ad(1), SkipReason::AlreadyActive),
        ] {
            assert_eq!(plan(&state, &candidate), StagePlan::Skip(reason));
        }
    }

    #[test]
    fn stable_buckets_and_inclusive_unpause_threshold() {
        assert_eq!(rollout_bucket("install", 1), 33);
        assert_eq!(rollout_bucket("install", 2), 54);
        assert!(kill_switch_blocked(None, 10));
        assert!(kill_switch_blocked(Some(5), 4));
        assert!(!kill_switch_blocked(Some(5), 5));
        assert!(!kill_switch_blocked(Some(5), 6));
    }

    proptest! {
        #[test]
        fn staging_preserves_the_active_slot(
            active in prop_oneof![Just(SlotId::Embedded), Just(SlotId::A), Just(SlotId::B)],
            version in 3..=u32::MAX,
        ) {
            let state = PackState {
                active,
                slot_a: Some(meta(2)),
                slot_b: Some(meta(2)),
                ..PackState::default()
            };
            let target_slot = if active == SlotId::A { SlotId::B } else { SlotId::A };
            let expected = StagePlan::Stage { target_slot };
            prop_assert_eq!(plan(&state, &ad(version)), expected);
            prop_assert_ne!(target_slot, state.active);
            let next = activate_staged(state.clone(), target_slot, meta(version), &meta(1)).unwrap();
            prop_assert_eq!(next.ota_meta(active), state.ota_meta(active));
            prop_assert_eq!(next.active, target_slot);
        }

        #[test]
        fn rollout_is_stable_and_strict(install in ".*", version in 2..=u32::MAX) {
            let bucket = rollout_bucket(&install, version);
            prop_assert!(bucket < 100);
            prop_assert_eq!(rollout_bucket(&install, version), bucket);
            let mut candidate = ad(version);
            for pct in [0, bucket, bucket + 1, 100] {
                candidate.rollout_pct = pct;
                let plan = plan_ota_stage(&PackState::default(), &candidate, &meta(1), 0, 1, &install);
                prop_assert_eq!(matches!(plan, StagePlan::Stage { .. }), pct > bucket);
            }
        }
    }
}
