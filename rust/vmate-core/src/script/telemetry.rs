use super::*;
use std::sync::Weak;
use vmate_domain::pack_state::{
    PackErrorKind as Kind, PackErrorPhase as Phase, PackErrorRecord, PackErrorSummary,
};

pub fn install_hash(regno: &str, device_id: &str) -> String {
    hex::encode(Sha256::digest(format!(
        "vmate:install:v1\n{}\n{}",
        regno.trim().to_ascii_uppercase(),
        device_id.trim()
    )))
}

pub(super) fn scrub(message: &str) -> String {
    // A runtime error can contain the entire page or a request. Drop the tail
    // at the first sensitive field, including unquoted / multiline values.
    let mut clean = String::new();
    for word in message.split_whitespace() {
        let word = word.trim_start_matches('@');
        let lower = word.to_ascii_lowercase();
        if word.contains(['<', '>', '=', '@'])
            || [
                "cookie",
                "token",
                "csrf",
                "session",
                "authorization",
                "bearer",
                "password",
                "secret",
                "regno",
                "authorizedid",
                "otp",
                "&lt;",
            ]
            .iter()
            .any(|s| lower.contains(s))
            || word.len() > 64
            || word.bytes().filter(u8::is_ascii_digit).count() >= 5
        {
            break;
        }
        if !clean.is_empty() {
            clean.push(' ');
        }
        clean.extend(word.chars().filter(|c| !c.is_control()));
        if clean.len() >= 240 {
            break;
        }
    }
    clean.chars().take(240).collect()
}

#[derive(Default)]
pub(super) struct Errors {
    owner: Option<Weak<crate::Slot>>,
    records: Vec<Item>,
    last_flush: Option<i64>,
    scheduled: bool,
    urgent: bool,
}

struct Item {
    pack: SlotMeta,
    report: PackErrorRecord,
    unsent: u32,
}

impl Errors {
    fn owner(&mut self, owner: Option<Weak<crate::Slot>>) {
        if !matches!((&self.owner, &owner), (None, None))
            && !self
                .owner
                .as_ref()
                .zip(owner.as_ref())
                .is_some_and(|(a, b)| a.ptr_eq(b))
        {
            *self = Self {
                owner,
                ..Self::default()
            };
        }
    }

    fn push(&mut self, pack: &SlotMeta, mut record: PackErrorRecord) {
        let previous = self.records.iter().position(|item| {
            let old = &item.report;
            item.pack.sha256 == pack.sha256
                && (
                    old.entry.as_str(),
                    old.phase,
                    old.error_kind,
                    old.message.as_str(),
                ) == (
                    record.entry.as_str(),
                    record.phase,
                    record.error_kind,
                    record.message.as_str(),
                )
        });
        let mut unsent = 1;
        if let Some(i) = previous {
            let old = self.records.remove(i);
            record.count = old.report.count.saturating_add(1);
            record.quarantined |= old.report.quarantined;
            unsent = (old.unsent + 1).min(10000);
        } else if self.records.len() == 20 {
            self.records.remove(0);
        }
        self.records.push(Item {
            pack: pack.clone(),
            report: record,
            unsent,
        });
    }

    pub(super) fn recent(&mut self, owner: Option<Weak<crate::Slot>>) -> Vec<PackErrorSummary> {
        self.owner(owner);
        self.records
            .iter()
            .rev()
            .map(|item| {
                let r = &item.report;
                let name = |value: serde_json::Value| value.as_str().unwrap_or_default().to_owned();
                PackErrorSummary {
                    entry: r.entry.clone(),
                    phase: name(serde_json::json!(r.phase)),
                    error_kind: name(serde_json::json!(r.error_kind)),
                    message: r.message.clone(),
                    count: r.count,
                    quarantined: r.quarantined,
                    at: r.at,
                }
            })
            .collect()
    }
}

impl Engine {
    pub(crate) fn entry_ok(&self, pack: &Arc<LoadedPack>, entry: &str) {
        if Arc::ptr_eq(&self.active(), pack) {
            lock(&self.failures).remove(entry);
        }
    }

    /// Only failures from the currently published generation can change its overlay.
    pub(crate) fn entry_failed(
        &self,
        core: &Core,
        pack: &Arc<LoadedPack>,
        entry: &str,
        mut phase: Phase,
        message: &str,
    ) -> bool {
        let lower = message.to_ascii_lowercase();
        let error_kind = if lower.contains("out of memory")
            || lower.contains("memory limit")
            || lower.split_whitespace().any(|w| w == "oom")
        {
            phase = Phase::Oom;
            Kind::Oom
        } else if lower.contains("budget") {
            phase = Phase::Budget;
            Kind::BudgetExceeded
        } else if lower.contains("timeout") {
            Kind::Timeout
        } else if phase == Phase::Parse {
            Kind::ParseError
        } else if lower.contains("limit") {
            phase = Phase::Lower;
            Kind::IrLimit
        } else if lower.contains("prop") {
            phase = Phase::Lower;
            Kind::PropError
        } else {
            Kind::LuaError
        };
        let mut quarantined = false;
        let result = self.switch(core, |packs, _| {
            if Arc::ptr_eq(&self.active(), pack)
                && !pack.is_factory
                && !self.is_override()
                && !lock(&self.failures).insert(entry.to_owned())
                && !packs
                    .snapshot()
                    .quarantined_entries
                    .iter()
                    .any(|p| p == entry)
            {
                packs.set_entries(Some(entry))?;
                quarantined = true;
            }
            Ok(())
        });
        if let Err(e) = result {
            warn!(%e,"entry quarantine not saved");
        }
        core.record_pack_error(
            &pack.meta,
            PackErrorRecord {
                entry: entry.chars().take(80).collect(),
                phase,
                error_kind,
                message: scrub(message),
                count: 1,
                quarantined,
                at: core.shared.unix_now().try_into().unwrap_or_default(),
            },
        );
        quarantined
    }
}

impl Core {
    pub(super) fn record_pack_error(&self, pack: &SlotMeta, record: PackErrorRecord) {
        if let Ok(cell) = self.script_cell() {
            let owner = self.current().ok().map(|slot| Arc::downgrade(&slot));
            let mut errors = lock(&cell.errors);
            errors.owner(owner);
            errors.urgent |= record.quarantined;
            errors.push(pack, record);
            drop(errors);
            self.schedule_pack_report();
        }
    }

    pub(super) async fn pack_hash(&self) -> Option<String> {
        if self.is_demo() || self.is_demo_preview() {
            return None;
        }
        self.signed_in_regno()
            .await
            .filter(|r| !r.trim().is_empty())
            .map(|r| install_hash(&r, &self.registration().0))
    }

    pub(super) fn queue_report(&self, delay: u64) {
        let Some(core) = self.me.get().cloned() else {
            return;
        };
        let flow = mint_flow_id("pack.report");
        let wait = (delay != 0).then(|| self.shared.runtime.sleep(delay));
        self.shared
            .runtime
            .spawn(&flow.clone(), async move {
                if let Some(wait) = wait {
                    wait.await;
                }
                if let Some(core) = core.upgrade() {
                    core.send_pack_report(&flow, delay != 0).await;
                }
            })
            .detach();
    }

    async fn send_pack_report(&self, flow: &str, timer: bool) {
        let Ok(cell) = self.script_cell() else { return };
        let mut reported = cell.reported.lock().await;
        if timer {
            lock(&cell.errors).scheduled = false;
        }
        let (Some(server), Ok(owner), Some(hash)) = (
            self.configured_server(),
            self.current(),
            self.pack_hash().await,
        ) else {
            return;
        };
        let linked = self.has_server_identity(flow.to_owned()).await;
        if !self.is_current(&owner) {
            return;
        }
        self.check_pack_owner();
        let Some(engine) = self.opened_scripts() else {
            return;
        };
        let stale = *lock(&engine.assignment) != self.pack_assignment();
        if stale && engine.follow_assignment(self).is_err() {
            return;
        }
        let pack = engine.telemetry(self);
        let next = (server, hash.clone(), linked, pack);
        let rollback = next.3.last_rollback.is_some()
            && reported
                .as_ref()
                .is_none_or(|old| old.3.last_rollback != next.3.last_rollback);
        if reported.as_ref() != Some(&next)
            && self
                .report_script_pack(flow, &hash, linked, &next.3, &owner)
                .await
        {
            *reported = Some(next);
        }
        if !self.is_current(&owner) {
            return;
        }
        let batches = {
            let mut errors = lock(&cell.errors);
            errors.owner(Some(Arc::downgrade(&owner)));
            if !errors.records.iter().any(|item| item.unsent > 0) {
                return;
            }
            let now = self.shared.runtime.now_ms();
            let remaining = errors.last_flush.map_or(0, |last| {
                last.saturating_add(60000)
                    .saturating_sub(now)
                    .clamp(0, 60000)
            });
            if !rollback && !errors.urgent && remaining > 0 {
                if !errors.scheduled {
                    errors.scheduled = true;
                    drop(errors);
                    self.queue_report(remaining as u64);
                }
                return;
            }
            errors.last_flush = Some(now);
            errors.urgent = false;
            let mut batches = std::collections::BTreeMap::new();
            for item in &mut errors.records {
                if item.unsent == 0 {
                    continue;
                }
                let mut record = item.report.clone();
                record.count = std::mem::take(&mut item.unsent);
                batches
                    .entry(item.pack.sha256.clone())
                    .or_insert_with(|| (item.pack.clone(), Vec::new()))
                    .1
                    .push(record);
            }
            batches
        };
        for (pack, records) in batches.into_values() {
            if !self.is_current(&owner) {
                break;
            }
            if !self
                .report_pack_errors(flow, &hash, linked, &pack, &records)
                .await
            {
                let mut errors = lock(&cell.errors);
                for r in records {
                    if let Some(item) = errors.records.iter_mut().find(|i| {
                        i.pack.sha256 == pack.sha256
                            && i.report.entry == r.entry
                            && i.report.phase == r.phase
                            && i.report.error_kind == r.error_kind
                            && i.report.message == r.message
                    }) {
                        item.unsent = (item.unsent + r.count).min(10000);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_matches_convex() {
        assert_eq!(
            install_hash(" 22bce0001 ", " phone-42 "),
            "b4e88bce841059f467606f71af0004816305fb3ea14cc68e8889820e8e29cb36"
        );
    }

    #[test]
    fn scrubs_private_values_and_keeps_source_location() {
        for secret in [
            "Cookie: sid=bad",
            "<div>student</div>",
            "token secret",
            "_csrf=abc",
            "22BCE0001",
            "Authorization: Bearer abc",
        ] {
            assert_eq!(
                scrub(&format!("vtop/marks.luau:42:  bad\n response {secret}")),
                "vtop/marks.luau:42: bad response"
            );
        }
        assert_eq!(scrub(&"a ".repeat(180)).chars().count(), 240);
    }
}
