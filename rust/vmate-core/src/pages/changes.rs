//! The change inbox: what a fetch brought that the cached copy did not have (attendance posted
//! or corrected, a course crossing 75%, marks, timetable, exams, grades, an outing decided, new
//! course files, the academic calendar), one [`Change`] each, kept newest first in
//! `changes.json` beside the cache (not under `pages/`, so clearing pages keeps it).
//! [`Core::write`] calls [`Core::record_changes`] before a page is overwritten.
//!
//! A change's title is what it is about (the course by name, never its code when the name is
//! known; "General outing"; "Academic calendar"), its body says what happened ("Attendance
//! posted · 2 classes present, now 84%"), and its delta the values it moved between
//! ("84%" → "82%"), for the inbox to draw without reading the body.
//!
//! Nothing is recorded for a page's first copy, nor for the first write of each page after the
//! semester pick changes (that copy may be months old). Opening a page counts its kind as seen
//! ([`Core::mark_page_seen`]). Logs carry counts and kinds only.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::PoisonError;

use serde::de::DeserializeOwned;
use tracing::{info, warn};
use vtop_analytics::changes_diff::{
    Change, ChangeKind, ChangeStore, Context, NotificationBatch, UrgentContext, Version, add,
    compared, detect, kind_name, prime, resolve_urgent, trim,
};
use vtop_analytics::records::Attendance;
use vtop_client::types::{
    AttendanceData, ExamScheduleData, FullAttendanceData, GeneralOutingData, GradeViewData,
    MarksData, TimetableData, WeekendOutingData,
};

use crate::pages::exams::EXAMS;
use crate::pages::grades::GRADES;
use crate::pages::marks::MARKS;
use crate::pages::outing::{GENERAL, VACATION, WEEKEND};
use crate::{ATTENDANCE, ATTENDANCE_DETAIL, Core, PAGES, SELECTED, TIMETABLE, traced_sync};

pub(crate) const FILE: &str = "changes.json";

impl Core {
    /// The recorded changes, newest first.
    pub fn changes(&self, flow: String) -> Vec<Change> {
        traced_sync("changes", &flow, || {
            let mut changes = self.store().changes;
            if changes.iter().any(|c| c.urgent) {
                let ctx = self.urgent_context(&changes, None);
                if resolve_urgent(&mut changes, &ctx) {
                    self.update_store(|store| {
                        resolve_urgent(&mut store.changes, &ctx);
                    });
                }
            }
            Ok(changes)
        })
        .unwrap_or_default()
    }

    /// Changes since the last notification watermark (defaulting to 24 h on first run) whose kind
    /// is enabled in settings. Does not advance the watermark until [`Self::mark_changes_notified`]
    /// is called after Kotlin posts them.
    pub fn changes_to_notify(&self, flow: String) -> NotificationBatch {
        traced_sync("changes_to_notify", &flow, || {
            let now_ms = self.schedule.runtime.clock().now_ms();
            Ok(self
                .store()
                .select_notifications(now_ms, &self.settings().notify_off))
        })
        .unwrap_or_else(|_| NotificationBatch {
            changes: Vec::new(),
            watermark_ms: self.schedule.runtime.clock().now_ms(),
        })
    }

    /// Advances the persisted notification watermark once Kotlin has posted the batch.
    pub fn mark_changes_notified(&self, flow: String, at_ms: i64) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("mark_changes_notified", &flow, || {
            self.update_store(|store| {
                store.notified_ms = Some(store.notified_ms.map_or(at_ms, |prev| prev.max(at_ms)));
            });
            Ok(())
        });
    }

    /// How many changes came after the inbox (or their page) was last seen.
    pub fn unseen_changes(&self, flow: String) -> u32 {
        traced_sync("unseen_changes", &flow, || Ok(self.store().unseen_count())).unwrap_or(0)
    }

    /// The ids of the changes [`Self::unseen_changes`] counts.
    pub fn unseen_change_ids(&self, flow: String) -> Vec<String> {
        traced_sync("unseen_change_ids", &flow, || {
            let store = self.store();
            Ok(store
                .changes
                .iter()
                .filter(|c| store.unseen(c))
                .map(|c| c.id.clone())
                .collect())
        })
        .unwrap_or_default()
    }

    /// Every change so far counts as seen.
    pub fn mark_changes_seen(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("mark_changes_seen", &flow, || {
            self.update_store(|store| {
                store.seen_ms = store
                    .changes
                    .first()
                    .map_or(store.seen_ms, |newest| newest.at_ms.max(store.seen_ms));
            });
            Ok(())
        });
    }

    /// The student opened the page that shows `kind`: its changes so far count as seen.
    pub fn mark_page_seen(&self, flow: String, kind: ChangeKind) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("mark_page_seen", &flow, || {
            self.update_store(|store| {
                if let Some(newest) = store.changes.iter().find(|c| c.kind == kind) {
                    let at = newest.at_ms;
                    let seen = store.seen_kinds.entry(kind).or_default();
                    *seen = (*seen).max(at);
                }
            });
            Ok(())
        });
    }

    /// Empties the inbox (what is compared stays primed).
    pub fn clear_changes(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("clear_changes", &flow, || {
            self.update_store(|store| store.changes.clear());
            info!("changes cleared");
            Ok(())
        });
    }
}

impl Core {
    /// The inbox file's size, for the app's storage cap.
    pub(crate) fn changes_bytes(&self) -> u64 {
        self.shared
            .fs
            .stat(&self.at(FILE))
            .map_or(0, |meta| meta.len)
    }

    /// Drops the oldest changes until the file is at most `max_bytes`.
    pub(crate) fn trim_changes(&self, max_bytes: u64) {
        self.update_store(|store| {
            let before = store.changes.len();
            trim(store, max_bytes);
            info!(
                dropped = before - store.changes.len(),
                kept = store.changes.len(),
                "changes trimmed"
            );
        });
    }
}

impl Core {
    /// Before `file` (a path under the cache dir) is replaced by `new`: the changes against the
    /// copy there, recorded. Only the pages compared here are read; any other write costs nothing.
    pub(crate) fn record_changes(&self, file: &str, value: &dyn Any, new: &[u8]) {
        let Some(rest) = file.strip_prefix(&format!("{PAGES}/")) else {
            return;
        };
        let (semester, page) = match rest.split_once('/') {
            Some((semester, page)) => (Some(semester), page),
            // Outings are kept outside a semester; nothing else there is compared.
            None if [GENERAL, WEEKEND, VACATION].contains(&rest) => (None, rest),
            None => return,
        };
        if !compared(page) {
            return;
        }
        let picked = self.read_kept::<String>(SELECTED);
        // Grades may come from the semester before the pick (no grades yet in the picked one).
        if page != GRADES && semester.is_some() && picked.as_deref() != semester {
            return;
        }
        let existing = self.shared.fs.exists(&self.at(file));
        let written = Written { value, json: new };
        let drafts = if existing {
            let context = Context {
                names: self.course_names(semester),
                today: self.ist_now().0,
            };
            let old = Saved { core: self, file };
            detect(page, &old, &written, &context)
        } else {
            Vec::new()
        };
        let urgent_ctx = can_resolve_urgent(page)
            .then(|| self.store().changes)
            .and_then(|kept| {
                kept.iter()
                    .any(|c| c.urgent)
                    .then(|| self.urgent_context(&kept, Some((file, &written))))
            });
        self.update_store(|store| {
            let was_primed = prime(store, picked.as_deref(), semester, page);
            if existing && was_primed && !drafts.is_empty() {
                let at_ms = self.shared.runtime.clock().now_ms();
                let added = add(store, drafts, semester, at_ms);
                let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
                for change in store.changes.iter().take(added) {
                    *kinds.entry(kind_name(change.kind)).or_default() += 1;
                }
                for (kind, n) in kinds {
                    info!(kind, n, "changes recorded");
                }
            }
            if let Some(ctx) = &urgent_ctx {
                resolve_urgent(&mut store.changes, ctx);
            }
        });
    }

    fn page_for_urgent<T: DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        file: &str,
        override_page: Option<(&str, &Written<'_>)>,
    ) -> Option<T> {
        if let Some((ov_file, written)) = override_page
            && ov_file == file
        {
            return written.decode();
        }
        self.read_kept(file)
    }

    /// Loads only the cached pages referenced by currently urgent changes, substituting
    /// `override_page` for a page being written before it lands on disk.
    fn urgent_context(
        &self,
        changes: &[Change],
        override_page: Option<(&str, &Written<'_>)>,
    ) -> UrgentContext {
        let mut ctx = UrgentContext {
            picked: self.read_kept::<String>(SELECTED),
            today: self.ist_now().0,
            ..UrgentContext::default()
        };
        for c in changes.iter().filter(|c| c.urgent) {
            match c.kind {
                ChangeKind::Attendance => {
                    if let Some(sem) = c.semester.as_deref() {
                        if !ctx.attendance.contains_key(sem)
                            && let Some(data) = self.page_for_urgent::<AttendanceData>(
                                &format!("{PAGES}/{sem}/{ATTENDANCE}"),
                                override_page,
                            )
                        {
                            ctx.attendance.insert(sem.to_string(), data);
                        }
                        if c.body.starts_with("Attendance corrected")
                            && let Some(key) = c.course_key.as_deref()
                        {
                            let pair = (sem.to_string(), key.to_string());
                            if !ctx.histories.contains_key(&pair)
                                && let Some(data) = self.page_for_urgent::<FullAttendanceData>(
                                    &format!("{PAGES}/{sem}/{ATTENDANCE_DETAIL}/{key}.json"),
                                    override_page,
                                )
                            {
                                ctx.histories.insert(pair, data);
                            }
                        }
                    }
                }
                ChangeKind::Exams => {
                    if let Some(sem) = c.semester.as_deref()
                        && !ctx.exams.contains_key(sem)
                        && let Some(data) = self.page_for_urgent::<ExamScheduleData>(
                            &format!("{PAGES}/{sem}/{EXAMS}"),
                            override_page,
                        )
                    {
                        ctx.exams.insert(sem.to_string(), data);
                    }
                }
                ChangeKind::Grades => {
                    if let Some(sem) = c.semester.as_deref()
                        && !ctx.grades.contains_key(sem)
                        && let Some(data) = self.page_for_urgent::<GradeViewData>(
                            &format!("{PAGES}/{sem}/{GRADES}"),
                            override_page,
                        )
                    {
                        ctx.grades.insert(sem.to_string(), data);
                    }
                }
                ChangeKind::Outing => match c.title.as_str() {
                    "General outing" if ctx.general_outing.is_none() => {
                        ctx.general_outing = self.page_for_urgent::<GeneralOutingData>(
                            &format!("{PAGES}/{GENERAL}"),
                            override_page,
                        );
                    }
                    "Vacation request" if ctx.vacation_outing.is_none() => {
                        ctx.vacation_outing = self.page_for_urgent::<GeneralOutingData>(
                            &format!("{PAGES}/{VACATION}"),
                            override_page,
                        );
                    }
                    "Weekend outing" if ctx.weekend_outing.is_none() => {
                        ctx.weekend_outing = self.page_for_urgent::<WeekendOutingData>(
                            &format!("{PAGES}/{WEEKEND}"),
                            override_page,
                        );
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        ctx
    }

    /// Course code → name, from `semester`'s saved attendance, then its timetable, marks and
    /// exam schedule (whichever names a course first), so a page that gives only the code
    /// still reads by name.
    fn course_names(&self, semester: Option<&str>) -> BTreeMap<String, String> {
        let mut names = BTreeMap::new();
        let Some(semester) = semester else {
            return names;
        };
        let mut name = |code: &str, name: &str| {
            let (code, name) = (code.trim(), name.trim());
            if !name.is_empty() && !name.eq_ignore_ascii_case(code) {
                names
                    .entry(code.to_string())
                    .or_insert_with(|| name.to_string());
            }
        };
        let page = |file: &str| format!("{PAGES}/{semester}/{file}");
        if let Some(data) = self.read_kept::<AttendanceData>(&page(ATTENDANCE)) {
            for course in Attendance::from(data).courses {
                name(&course.code, &course.name);
            }
        }
        if let Some(data) = self.read_kept_arc::<TimetableData>(&page(TIMETABLE)) {
            for slot in &data.slots {
                name(&slot.course_code, &slot.name);
            }
        }
        if let Some(data) = self.read_kept_arc::<MarksData>(&page(MARKS)) {
            for course in &data.records {
                name(&course.coursecode, &course.coursetitle);
            }
        }
        if let Some(data) = self.read_kept_arc::<ExamScheduleData>(&page(EXAMS)) {
            for paper in data.exams.iter().flat_map(|group| &group.records) {
                name(&paper.course_code, &paper.course_name);
            }
        }
        names
    }

    pub(super) fn store(&self) -> ChangeStore {
        let mut kept = self
            .shared
            .locks
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let path = self.at(FILE);
        // `changes.json` lives in `cache_dir`, which Android may clear externally at any time.
        if !self.is_demo_preview() && self.shared.fs.stat(&path).is_err() {
            *kept = None;
        }
        kept.get_or_insert_with(|| self.read::<ChangeStore>(FILE).unwrap_or_default())
            .clone()
    }

    pub(super) fn update_store(&self, change: impl FnOnce(&mut ChangeStore)) {
        let unseen = {
            let mut kept = self
                .shared
                .locks
                .changes
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let path = self.at(FILE);
            if !self.is_demo_preview() && self.shared.fs.stat(&path).is_err() {
                *kept = None;
            }
            let current =
                kept.get_or_insert_with(|| self.read::<ChangeStore>(FILE).unwrap_or_default());
            let mut next = current.clone();
            change(&mut next);
            if next == *current {
                return;
            }
            if !self.is_demo_preview()
                && let Some(parent) = path.parent()
            {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "a failed mkdir surfaces on the write immediately below"
                )]
                let _ = self.shared.fs.create_dir_all(parent);
            }
            if let Err(error) = self.try_write_plain(FILE, &next) {
                warn!(file = FILE, %error, "not saved");
                return;
            }
            let unseen = next.unseen_count();
            *current = next;
            unseen
        };
        self.events
            .shell
            .update(|view| view.unseen_changes = unseen);
    }

    /// Puts the inbox's unseen count in the shell (at open).
    pub(crate) fn push_unseen(&self) {
        let unseen = self.store().unseen_count();
        self.events
            .shell
            .update(|view| view.unseen_changes = unseen);
    }
}

/// Whether writing `page` can resolve or supersede an active `urgent` change.
fn can_resolve_urgent(page: &str) -> bool {
    matches!(
        page,
        ATTENDANCE | EXAMS | GRADES | GENERAL | VACATION | WEEKEND
    ) || page.starts_with(&format!("{ATTENDANCE_DETAIL}/"))
}

/// The copy on disk, through the decoded-page cache (a screen likely read it already).
struct Saved<'a> {
    core: &'a Core,
    file: &'a str,
}

impl Version for Saved<'_> {
    fn decode<T: DeserializeOwned + Clone + Send + Sync + 'static>(&self) -> Option<T> {
        self.core.read_kept(self.file)
    }
}

/// The copy being written: the value itself when it is the page's type, else its JSON.
struct Written<'a> {
    value: &'a dyn Any,
    json: &'a [u8],
}

impl Version for Written<'_> {
    fn decode<T: DeserializeOwned + Clone + Send + Sync + 'static>(&self) -> Option<T> {
        match self.value.downcast_ref::<T>() {
            Some(value) => Some(value.clone()),
            None => self.json.decode(),
        }
    }
}

#[cfg(test)]
mod tests;
