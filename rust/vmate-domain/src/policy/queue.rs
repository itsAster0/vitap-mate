//! Fetch queue state machine, with no I/O: pure `next(state, event) -> (state, effects)`.
//!
//! Waiting laned runs are ordered by a live numeric [`priority`] (higher starts first), recomputed
//! on every queue event; ties break by oldest (`at`), then `id`. How many run at once adapts as
//! congestion control does (AIMD): it starts at `fetch_lanes`, each quick page fetch adds one up
//! to `lanes_max`, and a network failure or a slow fetch halves it down to `lanes_min`. Over UDP
//! one runs at a time.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt;

use super::page_state::PageId;

/// How many recent fetch times decide [`FetchQueue::slow`].
const RECENT: usize = 3;

/// Upper bound on the age bonus so a long-waiting automatic run can overtake other automatic runs
/// without beating a student-requested (`user`) run.
pub const MAX_AGE_BONUS: i64 = 600;

/// Typed key for the fetch queue, flight deduplication, and retry cooldowns.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RunKey {
    /// One VTOP page under a semester (None when none is picked yet).
    Page {
        page: PageId,
        item: String,
        semester: Option<String>,
    },
    /// The semester list itself.
    Semesters { semester: Option<String> },
    /// A request for spec `name` with no [`PageId`] of its own (grade details, a biometric day,
    /// the mentor), its argument values joined by `,`.
    Spec {
        name: &'static str,
        args: String,
        semester: Option<String>,
    },
    /// Academic calendar freshness refresh for `semester`.
    Calendar { semester: String },
    /// Exam-day schedule freshness refresh for `semester`.
    Exams { semester: String },
    /// The open-app stale sweep cooldown.
    Sweep,
    /// Background account proof (one at a time).
    Proof,
    /// Foreground "Fetch all" sync (one at a time; inner pages use their own [`RunKey::Page`]).
    FetchAll,
}

impl RunKey {
    /// The page or job name used for `on_screen` priority, `running_pages` and queue logs.
    pub fn page(&self) -> &'static str {
        match self {
            Self::Page { page, .. } => page.name(),
            Self::Semesters { .. } => "semesters",
            Self::Spec { name, .. } => name,
            Self::Calendar { .. } => "calendar",
            Self::Exams { .. } => "exams",
            Self::Sweep => "sweep",
            Self::Proof => "proof",
            Self::FetchAll => "fetch_all",
        }
    }

    /// Whether this key takes one of [`FetchQueue`]'s VTOP page-fetch lanes. Composite runs
    /// (`FetchAll`, whose inner pages take lanes) and non-VTOP jobs (`Proof`) join without
    /// occupying a lane or appearing in `running_pages`.
    pub fn uses_lane(&self) -> bool {
        matches!(
            self,
            Self::Page { .. }
                | Self::Semesters { .. }
                | Self::Spec { .. }
                | Self::Calendar { .. }
                | Self::Exams { .. }
        )
    }
}

impl fmt::Display for RunKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page {
                page,
                item,
                semester,
            } => write!(
                f,
                "{}/{}/{}",
                page.name(),
                item,
                semester.as_deref().unwrap_or("null")
            ),
            Self::Semesters { semester } => {
                write!(f, "semesters//{}", semester.as_deref().unwrap_or("null"))
            }
            Self::Spec {
                name,
                args,
                semester,
            } => write!(f, "{name}/{args}/{}", semester.as_deref().unwrap_or("null")),
            Self::Calendar { semester } => write!(f, "calendar/{semester}"),
            Self::Exams { semester } => write!(f, "exams/{semester}"),
            Self::Sweep => f.write_str("sweep"),
            Self::Proof => f.write_str("proof"),
            Self::FetchAll => f.write_str("fetch_all"),
        }
    }
}

/// Where a queued run came from; sets its base priority weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunSource {
    /// A screen's own fetch (open, return, pull, freshness from a visible feature).
    Screen,
    /// Fetch all or background sync.
    Sync,
    /// The open-app stale-page sweep.
    Sweep,
    /// Background attendance-history sync for mismatched courses.
    History,
    /// Any other background job (e.g. account proof).
    Background,
}

impl RunSource {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Sync => "sync",
            Self::Sweep => "sweep",
            Self::History => "history",
            Self::Background => "background",
        }
    }
}

/// The queue's limits (ms) and priority weights, read at each event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueConfig {
    /// The lane limit at start, after sign-out and when this tunable changes.
    pub fetch_lanes: i32,
    pub lanes_min: i32,
    pub lanes_max: i32,
    pub queue_drop_ms: i64,
    pub slow_fetch_ms: i64,
    pub user_weight: i64,
    pub shown_weight: i64,
    pub screen_weight: i64,
    pub sync_weight: i64,
    pub sweep_weight: i64,
    pub history_weight: i64,
    pub waiter_weight: i64,
    pub age_weight: i64,
}

impl QueueConfig {
    /// Default limits and priority weights matching `TunableKey` defaults.
    pub const DEFAULT: Self = Self {
        fetch_lanes: 2,
        lanes_min: 1,
        lanes_max: 40,
        queue_drop_ms: 60_000,
        slow_fetch_ms: 4_000,
        user_weight: 2_000,
        shown_weight: 300,
        screen_weight: 100,
        sync_weight: 60,
        sweep_weight: 40,
        history_weight: 20,
        waiter_weight: 20,
        age_weight: 1,
    };

    pub const fn source_weight(&self, source: RunSource) -> i64 {
        match source {
            RunSource::Screen => self.screen_weight,
            RunSource::Sync => self.sync_weight,
            RunSource::Sweep => self.sweep_weight,
            RunSource::History => self.history_weight,
            RunSource::Background => 0,
        }
    }
}

/// Priority of `ticket` at `now` (ms): higher starts first.
pub fn priority(ticket: &Ticket, queue: &FetchQueue, now: i64, config: QueueConfig) -> i64 {
    let base = ticket
        .priority
        .unwrap_or_else(|| config.source_weight(ticket.source));
    let user = if ticket.user { config.user_weight } else { 0 };
    let shown = if queue.is_shown(ticket.page()) {
        config.shown_weight
    } else {
        0
    };
    let waiters = i64::from(ticket.waiters).saturating_mul(config.waiter_weight);
    let waited_s = (now - ticket.at).max(0) / 1000;
    let age = waited_s
        .saturating_mul(config.age_weight)
        .min(MAX_AGE_BONUS);
    base + user + shown + waiters + age
}

/// One run of `key` started in `flow` at `at` (ms); `id` breaks ties deterministically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub id: u64,
    pub key: RunKey,
    pub flow: String,
    pub source: RunSource,
    pub priority: Option<i64>,
    pub user: bool,
    pub has_cache: bool,
    pub waiters: u32,
    pub at: i64,
    pub logged: bool,
}

impl Ticket {
    pub fn page(&self) -> &'static str {
        self.key.page()
    }
}

/// A key's run: waiting for a lane, holding one, or done with its last success at
/// `succeeded_at`. Queued and Running carry when the key's run before this one succeeded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot {
    Queued {
        ticket: Ticket,
        succeeded_at: Option<i64>,
    },
    Running {
        ticket: Ticket,
        succeeded_at: Option<i64>,
    },
    Cooldown {
        succeeded_at: i64,
    },
}

impl Slot {
    fn succeeded_at(&self) -> Option<i64> {
        match self {
            Self::Queued { succeeded_at, .. } | Self::Running { succeeded_at, .. } => *succeeded_at,
            Self::Cooldown { succeeded_at } => Some(*succeeded_at),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEvent {
    /// A new run; its key has none queued or running.
    Start(Ticket),
    /// Another caller joined `key`'s active run: raises waiter count, promotes `user` and base priority.
    Join {
        key: RunKey,
        source: RunSource,
        priority: Option<i64>,
        user: bool,
    },
    /// A caller stopped waiting on run `ticket_id` of `key`: lowers waiter count without cancelling.
    Leave { ticket_id: u64, key: RunKey },
    /// A screen showing `page` came (`on`) or went.
    Shown { page: String, on: bool },
    /// A page fetch in `flow` succeeded in `ms` and came over UDP or not.
    Fetched { flow: String, ms: i64, udp: bool },
    /// Run `ticket_id` of `key` ended: it `succeeded`, or failed (`offline`: for want of the
    /// network or VTOP), was dropped or cancelled.
    Finished {
        ticket_id: u64,
        key: RunKey,
        flow: String,
        succeeded: bool,
        offline: bool,
    },
    /// Sign-out: every run goes, and which succeeded is forgotten.
    CancelAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEffect {
    /// The run got a lane.
    Go(u64),
    /// The run waited off screen too long and won't run.
    Drop(u64),
    Cancel(u64),
    /// A line for src `fetch.queue`.
    Log {
        msg: &'static str,
        flow: String,
        fields: Vec<(&'static str, String)>,
    },
}

#[derive(Debug, Clone)]
pub struct QueueStep {
    pub queue: FetchQueue,
    pub effects: Vec<QueueEffect>,
}

/// Each key's [`Slot`], the pages on screen (with how many screens show each), the last few
/// fetch times (ms) and whether the last came over UDP, the lanes in use, the adaptive lane
/// `limit` and the `start` it was set from (0: not yet). [`FetchQueue::next`] gives the state
/// after an event and what to do about it; every event drops stale waiting runs and starts the
/// highest-priority waiting run while a lane is free.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FetchQueue {
    pub slots: BTreeMap<RunKey, Slot>,
    pub on_screen: BTreeMap<String, i32>,
    pub took: Vec<i64>,
    pub udp: bool,
    pub lanes: i32,
    pub limit: i32,
    pub start: i32,
    pub next_id: u64,
}

impl FetchQueue {
    /// `key`'s run queued or running, if one is.
    pub fn active(&self, key: &RunKey) -> Option<&Ticket> {
        match self.slots.get(key)? {
            Slot::Queued { ticket, .. } | Slot::Running { ticket, .. } => Some(ticket),
            Slot::Cooldown { .. } => None,
        }
    }

    /// Whether `key`'s last run succeeded at most `ms` before `now`.
    pub fn succeeded_within(&self, key: &RunKey, ms: i64, now: i64) -> bool {
        self.slots
            .get(key)
            .and_then(Slot::succeeded_at)
            .is_some_and(|at| now - at <= ms)
    }

    /// The lane limit, from `fetch_lanes` again when that changed (or after sign-out), within
    /// `lanes_min..=lanes_max` (the max wins when they cross).
    fn limit(&mut self, config: QueueConfig) -> i32 {
        if self.start != config.fetch_lanes {
            self.start = config.fetch_lanes;
            self.limit = config.fetch_lanes;
        }
        let max = config.lanes_max.max(1);
        self.limit = self.limit.clamp(config.lanes_min.clamp(1, max), max);
        self.limit
    }

    /// One more lane after a quick fetch, half after a slow or failed one.
    fn adapt(&mut self, config: QueueConfig, grow: bool) {
        let limit = self.limit(config);
        self.limit = if grow { limit + 1 } else { limit / 2 };
        self.limit(config);
    }

    pub fn is_shown(&self, page: &str) -> bool {
        self.on_screen.contains_key(page)
    }

    /// Most of the last few fetches took over `slow_fetch_ms`, or the last came over UDP.
    pub fn slow(&self, config: QueueConfig) -> bool {
        let mut took = self.took.clone();
        took.sort_unstable();
        let median = took
            .get(took.len().saturating_sub(1) / 2)
            .copied()
            .unwrap_or(0);
        self.udp || median > config.slow_fetch_ms
    }

    /// Pages of the laned runs holding a lane, oldest first.
    pub fn running_pages(&self) -> Vec<String> {
        let mut running: Vec<&Ticket> = self
            .slots
            .values()
            .filter_map(|slot| match slot {
                Slot::Running { ticket, .. } if ticket.key.uses_lane() => Some(ticket),
                _ => None,
            })
            .collect();
        running.sort_by_key(|t| t.id);
        running.into_iter().map(|t| t.page().to_owned()).collect()
    }

    pub fn next(self, event: QueueEvent, now: i64, config: QueueConfig) -> QueueStep {
        match event {
            QueueEvent::Start(t) => {
                let before = match self.slots.get(&t.key) {
                    Some(Slot::Cooldown { succeeded_at }) => Some(*succeeded_at),
                    _ => None,
                };
                let mut q = self;
                q.next_id = q.next_id.max(t.id + 1);
                q.slots.insert(
                    t.key.clone(),
                    Slot::Queued {
                        ticket: t.clone(),
                        succeeded_at: before,
                    },
                );
                let mut step = q.pump(&t.flow, now, config);
                let q = &mut step.queue;
                let still_queued = matches!(
                    q.slots.get(&t.key),
                    Some(Slot::Queued { ticket, .. }) if ticket.id == t.id
                );
                if !still_queued {
                    return step;
                }
                let position = q
                    .waiting(now, config)
                    .iter()
                    .position(|w| w.id == t.id)
                    .map_or(0, |i| i + 1);
                let prio = priority(&t, q, now, config);
                let fields = vec![
                    ("page", t.page().to_owned()),
                    ("position", position.to_string()),
                    ("priority", prio.to_string()),
                    ("waiters", t.waiters.to_string()),
                    ("source", t.source.name().to_owned()),
                    ("user", t.user.to_string()),
                    ("lanes", q.lanes.to_string()),
                ];
                if let Some(Slot::Queued { ticket, .. }) = q.slots.get_mut(&t.key) {
                    ticket.logged = true;
                }
                step.effects.push(QueueEffect::Log {
                    msg: "queued",
                    flow: t.flow.clone(),
                    fields,
                });
                step
            }
            QueueEvent::Join {
                key,
                source,
                priority: join_priority,
                user,
            } => {
                let flow = self.active(&key).map_or_default(|t| t.flow.clone());
                let mut q = self;
                if let Some(Slot::Queued { ticket, .. } | Slot::Running { ticket, .. }) =
                    q.slots.get_mut(&key)
                {
                    ticket.waiters = ticket.waiters.saturating_add(1);
                    if user {
                        ticket.user = true;
                    }
                    let cur_base = ticket
                        .priority
                        .unwrap_or_else(|| config.source_weight(ticket.source));
                    let new_base = join_priority.unwrap_or_else(|| config.source_weight(source));
                    if new_base > cur_base {
                        ticket.source = source;
                        ticket.priority = join_priority;
                    }
                }
                q.pump(&flow, now, config)
            }
            QueueEvent::Leave { ticket_id, key } => {
                let flow = match self.active(&key) {
                    Some(t) if t.id == ticket_id => t.flow.clone(),
                    _ => {
                        return QueueStep {
                            queue: self,
                            effects: Vec::new(),
                        };
                    }
                };
                let mut q = self;
                if let Some(Slot::Queued { ticket, .. } | Slot::Running { ticket, .. }) =
                    q.slots.get_mut(&key)
                    && ticket.id == ticket_id
                {
                    ticket.waiters = ticket.waiters.saturating_sub(1);
                }
                q.pump(&flow, now, config)
            }
            QueueEvent::Shown { page, on } => {
                let mut q = self;
                let n = q.on_screen.get(&page).copied().unwrap_or(0) + if on { 1 } else { -1 };
                if n <= 0 {
                    q.on_screen.remove(&page);
                } else {
                    q.on_screen.insert(page, n);
                }
                q.pump("", now, config)
            }
            QueueEvent::Fetched { flow, ms, udp } => {
                let mut q = self;
                q.took.push(ms);
                let extra = q.took.len().saturating_sub(RECENT);
                q.took.drain(..extra);
                q.udp = udp;
                // UDP runs one at a time however it goes; its times say nothing of the lanes.
                if !udp {
                    q.adapt(config, ms <= config.slow_fetch_ms);
                }
                q.pump(&flow, now, config)
            }
            QueueEvent::Finished {
                ticket_id,
                key,
                flow,
                succeeded,
                offline,
            } => {
                let mine = self.active(&key).is_some_and(|t| t.id == ticket_id);
                let mut q = self;
                if mine && offline && key.uses_lane() {
                    q.adapt(config, false);
                }
                if mine {
                    let before = q.slots.get(&key).and_then(Slot::succeeded_at);
                    if succeeded {
                        q.slots.insert(key, Slot::Cooldown { succeeded_at: now });
                    } else if let Some(succeeded_at) = before {
                        q.slots.insert(key, Slot::Cooldown { succeeded_at });
                    } else {
                        q.slots.remove(&key);
                    }
                }
                q.pump(&flow, now, config)
            }
            QueueEvent::CancelAll => {
                let mut ids: Vec<u64> = self
                    .slots
                    .keys()
                    .filter_map(|key| self.active(key).map(|t| t.id))
                    .collect();
                ids.sort_unstable();
                let mut q = self;
                q.slots.clear();
                // The next account starts from `fetch_lanes` again.
                q.start = 0;
                QueueStep {
                    queue: q,
                    effects: ids.into_iter().map(QueueEffect::Cancel).collect(),
                }
            }
        }
    }

    /// Waiting laned runs, highest priority first; ties break by oldest (`at`), then `id`.
    pub fn waiting(&self, now: i64, config: QueueConfig) -> Vec<Ticket> {
        let mut waiting: Vec<Ticket> = self
            .slots
            .values()
            .filter_map(|slot| match slot {
                Slot::Queued { ticket, .. } if ticket.key.uses_lane() => Some(ticket.clone()),
                _ => None,
            })
            .collect();
        waiting.sort_by_key(|t| (Reverse(priority(t, self, now, config)), t.at, t.id));
        waiting
    }

    /// Drops stale waiting runs, then starts unlaned runs and the next laned runs while a lane is free.
    fn pump(self, flow: &str, now: i64, config: QueueConfig) -> QueueStep {
        let mut effects = Vec::new();
        let mut q = self;
        let limit = q.limit(config);
        let want = if q.udp { 1 } else { limit };
        if want != q.lanes && q.lanes != 0 {
            let recent: Vec<String> = q.took.iter().map(i64::to_string).collect();
            effects.push(QueueEffect::Log {
                msg: "lanes",
                flow: flow.to_owned(),
                fields: vec![
                    ("from", q.lanes.to_string()),
                    ("to", want.to_string()),
                    ("limit", limit.to_string()),
                    ("udp", q.udp.to_string()),
                    ("recent_ms", recent.join(",")),
                ],
            });
        }
        let unlaned: Vec<Ticket> = q
            .slots
            .values()
            .filter_map(|slot| match slot {
                Slot::Queued { ticket, .. } if !ticket.key.uses_lane() => Some(ticket.clone()),
                _ => None,
            })
            .collect();
        let waiting = q.waiting(now, config);
        for t in unlaned {
            let succeeded_at = q.slots.get(&t.key).and_then(Slot::succeeded_at);
            q.slots.insert(
                t.key.clone(),
                Slot::Running {
                    ticket: t.clone(),
                    succeeded_at,
                },
            );
            effects.push(QueueEffect::Go(t.id));
        }
        for t in waiting {
            if t.user || !t.has_cache || q.is_shown(t.page()) || now - t.at <= config.queue_drop_ms
            {
                continue;
            }
            let prio = priority(&t, &q, now, config);
            match q.slots.get(&t.key).and_then(Slot::succeeded_at) {
                Some(succeeded_at) => {
                    q.slots
                        .insert(t.key.clone(), Slot::Cooldown { succeeded_at });
                }
                None => {
                    q.slots.remove(&t.key);
                }
            }
            effects.push(QueueEffect::Drop(t.id));
            effects.push(QueueEffect::Log {
                msg: "dropped",
                flow: t.flow.clone(),
                fields: vec![
                    ("page", t.page().to_owned()),
                    ("waited_ms", (now - t.at).to_string()),
                    ("priority", prio.to_string()),
                    ("waiters", t.waiters.to_string()),
                    ("source", t.source.name().to_owned()),
                ],
            });
        }
        q.lanes = want;
        loop {
            let running = q
                .slots
                .values()
                .filter(
                    |slot| matches!(slot, Slot::Running { ticket, .. } if ticket.key.uses_lane()),
                )
                .count();
            if running as i64 >= i64::from(want) {
                break;
            }
            let Some(t) = q.waiting(now, config).into_iter().next() else {
                break;
            };
            let prio = priority(&t, &q, now, config);
            let succeeded_at = q.slots.get(&t.key).and_then(Slot::succeeded_at);
            q.slots.insert(
                t.key.clone(),
                Slot::Running {
                    ticket: t.clone(),
                    succeeded_at,
                },
            );
            effects.push(QueueEffect::Go(t.id));
            if t.logged {
                effects.push(QueueEffect::Log {
                    msg: "started",
                    flow: t.flow.clone(),
                    fields: vec![
                        ("page", t.page().to_owned()),
                        ("waited_ms", (now - t.at).to_string()),
                        ("priority", prio.to_string()),
                        ("waiters", t.waiters.to_string()),
                        ("source", t.source.name().to_owned()),
                    ],
                });
            }
        }
        QueueStep { queue: q, effects }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_key(page: PageId, semester: Option<&str>) -> RunKey {
        RunKey::Page {
            page,
            item: String::new(),
            semester: semester.map(str::to_owned),
        }
    }

    fn ap1(page: PageId) -> RunKey {
        page_key(page, Some("AP1"))
    }

    #[test]
    fn run_key_display_matches_old_strings() {
        let detail = RunKey::Page {
            page: PageId::AttendanceDetail,
            item: "CSE1001.TH".into(),
            semester: Some("AP1".into()),
        };
        let calendar = RunKey::Calendar {
            semester: "AP1".into(),
        };
        for (key, shown, lane) in [
            (ap1(PageId::Attendance), "attendance//AP1", true),
            (page_key(PageId::Marks, None), "marks//null", true),
            (detail, "attendance_detail/CSE1001.TH/AP1", true),
            (
                RunKey::Semesters { semester: None },
                "semesters//null",
                true,
            ),
            (calendar, "calendar/AP1", true),
            (RunKey::Sweep, "sweep", false),
            (RunKey::Proof, "proof", false),
            (RunKey::FetchAll, "fetch_all", false),
        ] {
            assert_eq!(key.to_string(), shown);
            assert_eq!(key.uses_lane(), lane, "{shown}");
        }
    }

    const CONFIG: QueueConfig = QueueConfig {
        fetch_lanes: 1,
        lanes_max: 1,
        queue_drop_ms: 10_000,
        slow_fetch_ms: 5_000,
        ..QueueConfig::DEFAULT
    };

    #[derive(Default)]
    struct Q(FetchQueue);

    impl Q {
        fn on_with(
            &mut self,
            event: QueueEvent,
            now: i64,
            config: QueueConfig,
        ) -> Vec<QueueEffect> {
            let step = std::mem::take(&mut self.0).next(event, now, config);
            self.0 = step.queue;
            step.effects
        }

        fn on(&mut self, event: QueueEvent, now: i64) -> Vec<QueueEffect> {
            self.on_with(event, now, CONFIG)
        }

        fn start_with(
            &mut self,
            key: RunKey,
            at: i64,
            source: RunSource,
            user: bool,
            has_cache: bool,
            priority_override: Option<i64>,
        ) -> (u64, Vec<QueueEffect>) {
            let flow = format!("f.{key}");
            let ticket = Ticket {
                id: self.0.next_id,
                key,
                flow,
                source,
                priority: priority_override,
                user,
                has_cache,
                waiters: 1,
                at,
                logged: false,
            };
            let id = ticket.id;
            (id, self.on(QueueEvent::Start(ticket), at))
        }

        fn start_at(
            &mut self,
            key: RunKey,
            at: i64,
            user: bool,
            has_cache: bool,
        ) -> (u64, Vec<QueueEffect>) {
            self.start_with(key, at, RunSource::Screen, user, has_cache, None)
        }

        fn start(&mut self, key: RunKey) -> (u64, Vec<QueueEffect>) {
            self.start_at(key, 0, false, true)
        }
    }

    fn finished(id: u64, key: RunKey, succeeded: bool) -> QueueEvent {
        QueueEvent::Finished {
            ticket_id: id,
            key,
            flow: "f".into(),
            succeeded,
            offline: false,
        }
    }

    fn shown(page: &str, on: bool) -> QueueEvent {
        QueueEvent::Shown {
            page: page.into(),
            on,
        }
    }

    fn fetched(ms: i64, udp: bool) -> QueueEvent {
        QueueEvent::Fetched {
            flow: "f".into(),
            ms,
            udp,
        }
    }

    fn logs(effects: &[QueueEffect]) -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                QueueEffect::Log { msg, fields, .. } => {
                    let page = fields
                        .iter()
                        .find(|(key, _)| *key == "page")
                        .map_or("null", |(_, value)| value.as_str());
                    Some(format!("{msg} {page}"))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_free_lane_starts_the_run_at_once_and_the_next_waits_with_a_queued_line() {
        let mut q = Q::default();
        let (a, first) = q.start(ap1(PageId::Attendance));
        assert_eq!(first, vec![QueueEffect::Go(a)]);
        let (b, second) = q.start(ap1(PageId::Marks));
        assert!(!second.iter().any(|e| matches!(e, QueueEffect::Go(_))));
        assert_eq!(logs(&second), ["queued marks"]);
        assert_eq!(q.0.running_pages(), ["attendance"]);
        assert_eq!(q.0.active(&ap1(PageId::Marks)).map(|t| t.id), Some(b));
        let done = q.on(finished(a, ap1(PageId::Attendance), true), 300);
        assert!(done.contains(&QueueEffect::Go(b)));
        assert_eq!(logs(&done), ["started marks"]);
        assert_eq!(q.0.running_pages(), ["marks"]);
    }

    #[test]
    fn success_is_remembered_across_the_next_run_and_a_failure_keeps_the_old_one() {
        let mut q = Q::default();
        let tt = ap1(PageId::Timetable);
        let marks = ap1(PageId::Marks);
        let (a, _) = q.start(tt.clone());
        q.on(finished(a, tt.clone(), true), 1_000);
        assert!(matches!(q.0.slots.get(&tt), Some(Slot::Cooldown { .. })));
        assert!(q.0.succeeded_within(&tt, 60_000, 2_000));
        let (b, _) = q.start_at(tt.clone(), 2_000, false, true);
        assert!(q.0.succeeded_within(&tt, 60_000, 2_000));
        q.on(finished(b, tt.clone(), false), 3_000);
        assert_eq!(
            q.0.slots.get(&tt),
            Some(&Slot::Cooldown {
                succeeded_at: 1_000,
            })
        );
        let (c, _) = q.start(marks.clone());
        q.on(finished(c, marks.clone(), false), 0);
        assert_eq!(q.0.slots.get(&marks), None);
        assert!(!q.0.succeeded_within(&marks, 60_000, 0));
    }

    #[test]
    fn a_late_end_of_an_older_run_leaves_the_new_one_alone() {
        let mut q = Q::default();
        let marks = ap1(PageId::Marks);
        let (a, _) = q.start(marks.clone());
        q.on(QueueEvent::CancelAll, 0);
        let (b, _) = q.start(marks.clone());
        q.on(finished(a, marks.clone(), false), 0);
        assert_eq!(q.0.active(&marks).map(|t| t.id), Some(b));
    }

    #[test]
    fn leaving_a_page_drops_its_stale_automatic_run_at_once() {
        let mut q = Q::default();
        q.start(ap1(PageId::Profile));
        q.on(shown("marks", true), 0);
        let (marks, _) = q.start(ap1(PageId::Marks));
        assert!(
            !q.on(fetched(100, false), 20_000)
                .iter()
                .any(|e| matches!(e, QueueEffect::Drop(_)))
        );
        let left = q.on(shown("marks", false), 20_000);
        assert!(left.contains(&QueueEffect::Drop(marks)));
        assert_eq!(logs(&left), ["dropped marks"]);
        assert!(q.0.active(&ap1(PageId::Marks)).is_none());
    }

    #[test]
    fn priority_formula_parts_and_caps() {
        let mut q = Q::default();
        q.start(ap1(PageId::Profile));
        let (_, queued) = q.start_with(
            ap1(PageId::Marks),
            1_000,
            RunSource::Sweep,
            false,
            false,
            None,
        );
        let ticket = q.0.active(&ap1(PageId::Marks)).unwrap().clone();
        assert_eq!(priority(&ticket, &q.0, 1_000, CONFIG), 60);
        let fields = queued
            .iter()
            .find_map(|e| match e {
                QueueEffect::Log {
                    msg: "queued",
                    fields,
                    ..
                } => Some(fields),
                _ => None,
            })
            .expect("queued log line");
        assert!(fields.contains(&("priority", "60".into())), "{fields:?}");
        assert!(fields.contains(&("waiters", "1".into())), "{fields:?}");
        assert!(fields.contains(&("source", "sweep".into())), "{fields:?}");

        q.on(shown("marks", true), 1_000);
        assert_eq!(priority(&ticket, &q.0, 1_000, CONFIG), 360);
        assert_eq!(priority(&ticket, &q.0, 11_000, CONFIG), 370);
        assert_eq!(
            priority(&ticket, &q.0, 1_000 + 10_000_000, CONFIG),
            360 + MAX_AGE_BONUS
        );

        let mut auto_max = ticket.clone();
        auto_max.source = RunSource::Screen;
        auto_max.waiters = 10;
        let user_min = Ticket {
            id: 99,
            key: ap1(PageId::Exams),
            flow: "f.user".into(),
            source: RunSource::Background,
            priority: None,
            user: true,
            has_cache: false,
            waiters: 0,
            at: 1_000 + 10_000_000,
            logged: false,
        };
        assert!(
            priority(&user_min, &q.0, 1_000 + 10_000_000, CONFIG)
                > priority(&auto_max, &q.0, 1_000 + 10_000_000, CONFIG)
        );

        let mut custom = ticket.clone();
        custom.priority = Some(500);
        assert_eq!(priority(&custom, &q.0, 1_000, CONFIG), 500 + 300 + 20);
    }

    #[test]
    fn queue_orders_by_source_waiters_leave_shown_age_and_deterministic_ties() {
        let mut q = Q::default();
        let (blocker, _) = q.start(ap1(PageId::Profile));
        let (bg, _) = q.start_with(
            ap1(PageId::Grades),
            0,
            RunSource::Background,
            false,
            false,
            None,
        );
        let (hist, _) = q.start_with(
            ap1(PageId::AttendanceDetail),
            0,
            RunSource::History,
            false,
            false,
            None,
        );
        let (sweep, _) = q.start_with(ap1(PageId::Exams), 0, RunSource::Sweep, false, false, None);
        let (sync, _) = q.start_with(
            ap1(PageId::Timetable),
            0,
            RunSource::Sync,
            false,
            false,
            None,
        );
        let (screen, _) =
            q.start_with(ap1(PageId::Marks), 0, RunSource::Screen, false, false, None);
        let ids: Vec<u64> = q.0.waiting(0, CONFIG).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![screen, sync, sweep, hist, bg]);

        q.on(
            QueueEvent::Join {
                key: ap1(PageId::Exams),
                source: RunSource::Sweep,
                priority: None,
                user: false,
            },
            0,
        );
        q.on(
            QueueEvent::Join {
                key: ap1(PageId::Exams),
                source: RunSource::Sweep,
                priority: None,
                user: false,
            },
            0,
        );
        let ids: Vec<u64> = q.0.waiting(0, CONFIG).into_iter().map(|t| t.id).collect();
        assert_eq!(ids[..2], [screen, sweep]);
        q.on(
            QueueEvent::Leave {
                ticket_id: sweep,
                key: ap1(PageId::Exams),
            },
            0,
        );
        q.on(
            QueueEvent::Leave {
                ticket_id: sweep,
                key: ap1(PageId::Exams),
            },
            0,
        );
        q.on(
            QueueEvent::Leave {
                ticket_id: sweep + 999,
                key: ap1(PageId::Exams),
            },
            0,
        );
        assert_eq!(q.0.active(&ap1(PageId::Exams)).unwrap().waiters, 1);
        let ids: Vec<u64> = q.0.waiting(0, CONFIG).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![screen, sync, sweep, hist, bg]);

        let (fresh_screen, _) = q.start_with(
            ap1(PageId::Attendance),
            150_000,
            RunSource::Screen,
            false,
            false,
            None,
        );
        let waiting = q.0.waiting(150_000, CONFIG);
        let bg_pos = waiting.iter().position(|t| t.id == bg).unwrap();
        let fresh_pos = waiting.iter().position(|t| t.id == fresh_screen).unwrap();
        assert!(bg_pos < fresh_pos, "{waiting:?}");

        q.on(finished(blocker, ap1(PageId::Profile), true), 150_000);

        let mut tq = Q::default();
        tq.start(ap1(PageId::Profile));
        let (newer_low_id, _) = tq.start_with(
            ap1(PageId::Marks),
            500,
            RunSource::Screen,
            false,
            false,
            None,
        );
        let (older_high_id, _) = tq.start_with(
            ap1(PageId::Exams),
            100,
            RunSource::Screen,
            false,
            false,
            None,
        );
        let (same_at_a, _) = tq.start_with(
            ap1(PageId::Timetable),
            500,
            RunSource::Screen,
            false,
            false,
            None,
        );
        let (same_at_b, _) = tq.start_with(
            ap1(PageId::Grades),
            500,
            RunSource::Screen,
            false,
            false,
            None,
        );
        let order: Vec<u64> =
            tq.0.waiting(500, CONFIG)
                .into_iter()
                .map(|t| t.id)
                .collect();
        assert_eq!(
            order,
            vec![older_high_id, newer_low_id, same_at_a, same_at_b]
        );
    }

    fn ended(q: &mut Q, key: RunKey, offline: bool, config: QueueConfig) -> i32 {
        let id = q.0.next_id;
        let ticket = Ticket {
            id,
            key: key.clone(),
            flow: "f".into(),
            source: RunSource::Screen,
            priority: None,
            user: true,
            has_cache: false,
            waiters: 1,
            at: 0,
            logged: false,
        };
        q.on_with(QueueEvent::Start(ticket), 0, config);
        let event = QueueEvent::Finished {
            ticket_id: id,
            key,
            flow: "f".into(),
            succeeded: !offline,
            offline,
        };
        q.on_with(event, 0, config);
        q.0.lanes
    }

    #[test]
    fn network_failures_halve_the_lanes_and_quick_fetches_add_one_back() {
        let aimd = QueueConfig {
            fetch_lanes: 10,
            lanes_min: 2,
            lanes_max: 40,
            ..CONFIG
        };
        let marks = ap1(PageId::Marks);
        let mut q = Q::default();
        q.on_with(shown("marks", true), 0, aimd);
        assert_eq!(q.0.lanes, 10);
        assert_eq!(ended(&mut q, marks.clone(), true, aimd), 5);
        let halved = q.on_with(shown("marks", true), 0, aimd);
        assert!(logs(&halved).is_empty());
        assert_eq!(ended(&mut q, marks.clone(), true, aimd), 2);
        assert_eq!(ended(&mut q, marks.clone(), true, aimd), 2);
        assert_eq!(ended(&mut q, marks.clone(), false, aimd), 2);
        assert_eq!(ended(&mut q, RunKey::FetchAll, true, aimd), 2);
        let more = q.on_with(fetched(100, false), 0, aimd);
        assert_eq!(q.0.lanes, 3);
        assert_eq!(logs(&more), ["lanes null"]);
        for _ in 0..50 {
            q.on_with(fetched(100, false), 0, aimd);
        }
        assert_eq!(q.0.lanes, 40);
        q.on_with(fetched(9_000, false), 0, aimd);
        assert_eq!(q.0.lanes, 20);
        for _ in 0..3 {
            q.on_with(fetched(100, true), 0, aimd);
        }
        assert_eq!(q.0.lanes, 1);
        assert!(q.0.slow(aimd));
        q.on_with(fetched(100, false), 0, aimd);
        assert_eq!(q.0.lanes, 21);
        q.on_with(QueueEvent::CancelAll, 0, aimd);
        q.on_with(shown("marks", true), 0, aimd);
        assert_eq!(q.0.lanes, 10);
        let start = QueueConfig {
            fetch_lanes: 6,
            ..aimd
        };
        q.on_with(shown("marks", true), 0, start);
        assert_eq!(q.0.lanes, 6);
    }
}
