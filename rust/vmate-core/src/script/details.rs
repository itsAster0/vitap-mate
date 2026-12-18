use super::*;
use vmate_domain::pack_state::{
    PackHealthKind, PackRollbackSummary, PackSlotKind as Slot, PackSlotSummary, ScriptPackDetails,
    SlotHealth,
};

impl Core {
    /// A snapshot never boots a pack. In particular, looking at the settings
    /// screen cannot arm a pending trial or consume one of its attempts.
    pub async fn script_pack_details(&self, flow: String) -> Result<ScriptPackDetails, CoreError> {
        traced("script_pack_details", &flow, async {
            self.check_pack_owner();
            let install_hash = self.pack_hash().await;
            let install_hash_linked =
                install_hash.is_some() && self.has_server_identity(flow.clone()).await;
            let embedded = embedded_meta().ok_or_else(|| error("Missing embedded pack"))?;
            let engine = self.opened_scripts();
            let state = engine
                .as_ref()
                .map_or_else(|| self.read_pack_state(), |e| e.packs.snapshot());
            let running = engine.as_ref().map(|e| e.active());
            let assignment = self.pack_assignment();
            let dev = engine.as_ref().is_some_and(|e| e.is_override());
            let active = running.as_ref().map_or_else(
                || {
                    if !state.safe_mode
                        && state.ota_meta(state.active).is_some_and(|m| {
                            m.version >= embedded.version
                                && assignment.accepts(m.channel, &m.sha256)
                                && !state.quarantined.contains(&m.sha256)
                        })
                    {
                        state.active
                    } else {
                        SlotId::Embedded
                    }
                },
                |p| p.slot,
            );
            let kind = |slot| match slot {
                SlotId::Embedded => Slot::Embedded,
                SlotId::A => Slot::SlotA,
                SlotId::B => Slot::SlotB,
            };
            let active_slot = if dev { Slot::DevOverride } else { kind(active) };
            let meta = running
                .as_ref()
                .map(|p| &p.meta)
                .or_else(|| state.ota_meta(active))
                .unwrap_or(embedded);
            let fallback = if active == SlotId::Embedded {
                None
            } else {
                Some(kind(match state.health {
                    SlotHealth::Pending { fallback, .. } => fallback,
                    _ => state.confirmed_fallback.unwrap_or(SlotId::Embedded),
                }))
            };
            let (health, pending_attempts) = match if dev
                || (!state.safe_mode && active != state.active)
            {
                PackHealth::Confirmed
            } else {
                state.pack_health()
            } {
                PackHealth::Confirmed => (PackHealthKind::Confirmed, 0),
                PackHealth::Pending { attempts } => (PackHealthKind::Pending, u32::from(attempts)),
                PackHealth::RolledBack => (PackHealthKind::RolledBack, 0),
                PackHealth::SafeMode => (PackHealthKind::SafeMode, 0),
            };
            let mut slots = Vec::new();
            let mut active_content_sha256 = String::new();
            for (slot, info) in [
                (Slot::Embedded, Some(embedded)),
                (Slot::SlotA, state.slot_a.as_ref()),
                (Slot::SlotB, state.slot_b.as_ref()),
                (Slot::DevOverride, dev.then_some(meta)),
            ] {
                if slot == Slot::DevOverride && !dev {
                    continue;
                }
                let is_active = active_slot == slot;
                let content_sha256 = if is_active && let Some(pack) = &running {
                    pack.content_sha256.clone()
                } else if slot == Slot::Embedded {
                    crate::pack::decode_with_hash(EMBEDDED_PACK)
                        .map(|(_, hash)| hash)
                        .unwrap_or_default()
                } else if let Some(meta) = info {
                    let dir = if slot == Slot::SlotA {
                        "slot_a"
                    } else {
                        "slot_b"
                    };
                    self.shared
                        .fs
                        .read_capped_with_stamp(
                            &self.dir.join(format!("packs/{dir}/pack.tar.gz")),
                            MAX_ARCHIVE_BYTES as usize,
                        )
                        .ok()
                        .filter(|(bytes, _)| hex::encode(Sha256::digest(bytes)) == meta.sha256)
                        .and_then(|(bytes, _)| crate::pack::decode_with_hash(&bytes).ok())
                        .map(|(_, hash)| hash)
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                if is_active {
                    active_content_sha256 = content_sha256.clone();
                }
                slots.push(PackSlotSummary {
                    slot,
                    occupied: info.is_some(),
                    active: is_active,
                    confirmed_fallback: fallback == Some(slot),
                    channel: info.map_or(PackChannel::Stable, |m| m.channel),
                    version: info.map_or(0, |m| m.version),
                    sha256: info.map(|m| m.sha256.clone()).unwrap_or_default(),
                    content_sha256,
                });
            }
            let owner = self.current().ok().map(|s| Arc::downgrade(&s));
            let recent_errors = self
                .scripts
                .get()
                .and_then(|cell| cell.as_ref().ok())
                .map(|cell| lock(&cell.errors).recent(owner))
                .unwrap_or_default();
            Ok(ScriptPackDetails {
                active_channel: meta.channel,
                selected_channel: assignment.pack_channel,
                allowed_channels: self.allowed_channels(),
                pinned_sha256: assignment.pack_pin.map(|pin| pin.sha256),
                install_hash,
                install_hash_linked,
                active_slot,
                confirmed_fallback_slot: fallback,
                health,
                pending_attempts,
                safe_mode: state.safe_mode,
                active_version: meta.version,
                active_api: meta.api,
                engine_version: SCRIPT_ENGINE_VERSION,
                active_sha256: meta.sha256.clone(),
                active_content_sha256,
                slots,
                quarantined_entries: if active == SlotId::Embedded {
                    vec![]
                } else {
                    state.quarantined_entries
                },
                last_rollback: state.last_rollback.map(|r| PackRollbackSummary {
                    from_version: r.from_version,
                    from_sha256: r.from_sha256,
                    reason: r.reason,
                    at: r.at.try_into().unwrap_or_default(),
                }),
                recent_errors,
            })
        })
        .await
    }

    pub async fn set_script_pack_channel(
        &self,
        flow: String,
        channel: PackChannel,
    ) -> Result<ScriptPackDetails, CoreError> {
        crate::traced_sync("set_script_pack_channel", &flow, || {
            self.select_channel(channel)
        })?;
        self.sync_script_pack_now(flow).await
    }

    pub async fn sync_script_pack_now(&self, flow: String) -> Result<ScriptPackDetails, CoreError> {
        self.sync_script_pack(flow.clone()).await?;
        self.schedule_pack_report();
        self.script_pack_details(flow).await
    }

    pub async fn clear_script_quarantine(
        &self,
        flow: String,
    ) -> Result<ScriptPackDetails, CoreError> {
        crate::traced_sync("clear_script_quarantine", &flow, || {
            let engine = self.script_engine()?;
            engine
                .switch(self, |packs, _| {
                    lock(&engine.failures).clear();
                    packs.set_entries(None)
                })
                .map_err(error)
        })?;
        self.script_pack_details(flow).await
    }

    pub async fn exit_script_safe_mode(
        &self,
        flow: String,
    ) -> Result<ScriptPackDetails, CoreError> {
        crate::traced_sync("exit_script_safe_mode", &flow, || {
            self.set_script_safe_mode(false)
        })?;
        self.script_pack_details(flow).await
    }
}
