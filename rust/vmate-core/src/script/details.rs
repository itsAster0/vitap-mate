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
            // Mirror PackManager's 2-slot seeded A/B model even before the engine opens on disk.
            let mut slot_a = state.slot_a.clone();
            let mut slot_b = state.slot_b.clone();
            if slot_a.is_none() && slot_b.is_none() {
                slot_a = Some(embedded.clone());
            }
            let factory_slot = if slot_a.as_ref().is_some_and(|m| m.sha256 == embedded.sha256) {
                SlotId::A
            } else if slot_b.as_ref().is_some_and(|m| m.sha256 == embedded.sha256) {
                SlotId::B
            } else if slot_a.is_none() {
                SlotId::A
            } else {
                SlotId::B
            };
            let active = running.as_ref().map_or_else(
                || {
                    let candidate = match state.active {
                        SlotId::A => slot_a.as_ref().map(|m| (SlotId::A, m)),
                        SlotId::B => slot_b.as_ref().map(|m| (SlotId::B, m)),
                        SlotId::Embedded => None,
                    };
                    if !state.safe_mode
                        && let Some((slot, m)) = candidate
                        && m.version >= embedded.version
                        && (m.sha256 == embedded.sha256 || assignment.accepts(m.channel, &m.sha256))
                        && !state.quarantined.contains(&m.sha256)
                    {
                        slot
                    } else {
                        factory_slot
                    }
                },
                |p| match p.slot {
                    SlotId::A => SlotId::A,
                    SlotId::B => SlotId::B,
                    SlotId::Embedded => factory_slot,
                },
            );
            if state.safe_mode && slot_a.is_none() && factory_slot == SlotId::A {
                slot_a = Some(embedded.clone());
            } else if state.safe_mode && slot_b.is_none() && factory_slot == SlotId::B {
                slot_b = Some(embedded.clone());
            }
            let kind = |slot| match slot {
                SlotId::Embedded => Slot::SlotA,
                SlotId::A => Slot::SlotA,
                SlotId::B => Slot::SlotB,
            };
            let active_slot = if dev { Slot::DevOverride } else { kind(active) };
            let active_meta_from_slots = match active {
                SlotId::A => slot_a.as_ref(),
                SlotId::B => slot_b.as_ref(),
                SlotId::Embedded => None,
            };
            let meta = running
                .as_ref()
                .map(|p| &p.meta)
                .or(active_meta_from_slots)
                .unwrap_or(embedded);
            let active_is_factory = !dev && meta.sha256 == embedded.sha256;
            let fallback = if active_is_factory {
                None
            } else {
                let fb = match state.health {
                    SlotHealth::Pending { fallback, .. } => Some(fallback),
                    _ => state.confirmed_fallback,
                };
                fb.filter(|s| *s != active && *s != SlotId::Embedded)
                    .map(kind)
            };
            let (health, pending_attempts) = match if dev
                || (!state.safe_mode && state.active != SlotId::Embedded && active != state.active)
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
            let factory_content_sha = || {
                crate::pack::decode_with_hash(EMBEDDED_PACK)
                    .map(|(_, hash)| hash)
                    .unwrap_or_default()
            };
            let mut slots = Vec::new();
            let mut active_content_sha256 = String::new();
            for (slot, info) in [
                (Slot::SlotA, slot_a.as_ref()),
                (Slot::SlotB, slot_b.as_ref()),
                (Slot::DevOverride, dev.then_some(meta)),
            ] {
                if slot == Slot::DevOverride && !dev {
                    continue;
                }
                let is_active = active_slot == slot;
                let is_factory =
                    slot != Slot::DevOverride && info.is_some_and(|m| m.sha256 == embedded.sha256);
                let content_sha256 = if is_active && let Some(pack) = &running {
                    pack.content_sha256.clone()
                } else if is_factory {
                    factory_content_sha()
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
                    is_factory,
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
                quarantined_entries: if active_is_factory {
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

    pub async fn switch_script_pack_slot(
        &self,
        flow: String,
        slot: Slot,
    ) -> Result<ScriptPackDetails, CoreError> {
        let target = match slot {
            Slot::SlotA => SlotId::A,
            Slot::SlotB => SlotId::B,
            Slot::DevOverride | Slot::Embedded => {
                return Err(error("That slot cannot be activated."));
            }
        };
        crate::traced_sync("switch_script_pack_slot", &flow, || {
            let engine = self.script_engine()?;
            let snapshot = engine.packs.snapshot();
            let meta = snapshot
                .ota_meta(target)
                .ok_or_else(|| error("That slot is empty."))?;
            let embedded = embedded_meta().ok_or_else(|| error("Missing embedded pack"))?;
            let assignment = self.pack_assignment();
            let allowed = self.allowed_channels();
            if meta.sha256 != embedded.sha256 && !allowed.contains(&meta.channel) {
                return Err(error("Your account does not have access to that channel."));
            }
            let target_channel = meta.channel;
            engine
                .switch(self, |packs, _| packs.switch_slot(target).map(|_| ()))
                .map_err(error)?;
            if target_channel != assignment.pack_channel
                && allowed.contains(&target_channel)
                && let Err(error) = self.select_channel(target_channel)
            {
                tracing::debug!(
                    ?error,
                    ?target_channel,
                    "channel align after slot switch skipped"
                );
            }
            Ok(())
        })?;
        self.schedule_pack_report();
        self.script_pack_details(flow).await
    }
}
