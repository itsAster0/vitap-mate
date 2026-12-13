//! The fetch queue's state, with no I/O: pure `next(state, event) -> (state, effects)`.
//!
//! Waiting laned runs are ordered by a live numeric [`priority`] (higher starts first), recomputed
//! on every queue event; ties break by oldest (`at`), then `id`. How many run at once adapts as
//! congestion control does (AIMD): it starts at `fetch_lanes`, each quick page fetch adds one up
//! to `lanes_max`, and a network failure or a slow fetch halves it down to `lanes_min`.

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;
use std::fmt;
use std::hash::{Hash, Hasher};

use super::page_state::PageId;

/// How many recent fetch times decide [`FetchQueue::slow`].
const RECENT: usize = 3;

/// Upper bound on the age bonus so a long-waiting automatic run can overtake other automatic runs
/// without beating a student-requested (`user`) run.
pub const MAX_AGE_BONUS: i64 = 600;

/// Typed key for the fetch queue, flight deduplication and retry cooldowns.
///
/// For [`PageId::CoursePageCourse`], course identity lives inside the `PageId` variant itself, so
/// `item` is normalized to `""` for equality, hashing, ordering and [`fmt::Display`].
#[derive(Clone, Debug)]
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
    /// Periodic background sync (one at a time; inner pages use their own [`RunKey::Page`]).
    BackgroundSync,
}

#[derive(PartialEq, Eq, Hash, PartialOrd, Ord)]
enum CanonicalRunKey<'a> {
    Page {
        page: &'a PageId,
        item: &'a str,
        semester: Option<&'a str>,
    },
    Semesters {
        semester: Option<&'a str>,
    },
    Spec {
        name: &'static str,
        args: &'a str,
        semester: Option<&'a str>,
    },
    Calendar {
        semester: &'a str,
    },
    Exams {
        semester: &'a str,
    },
    Sweep,
    Proof,
    FetchAll,
    BackgroundSync,
}

impl RunKey {
    fn canonical(&self) -> CanonicalRunKey<'_> {
        match self {
            Self::Page {
                page,
                item,
                semester,
            } => CanonicalRunKey::Page {
                page,
                item: match page {
                    PageId::CoursePageCourse { .. } => "",
                    _ => item.as_str(),
                },
                semester: semester.as_deref(),
            },
            Self::Semesters { semester } => CanonicalRunKey::Semesters {
                semester: semester.as_deref(),
            },
            Self::Spec {
                name,
                args,
                semester,
            } => CanonicalRunKey::Spec {
                name,
                args: args.as_str(),
                semester: semester.as_deref(),
            },
            Self::Calendar { semester } => CanonicalRunKey::Calendar {
                semester: semester.as_str(),
            },
            Self::Exams { semester } => CanonicalRunKey::Exams {
                semester: semester.as_str(),
            },
            Self::Sweep => CanonicalRunKey::Sweep,
            Self::Proof => CanonicalRunKey::Proof,
            Self::FetchAll => CanonicalRunKey::FetchAll,
            Self::BackgroundSync => CanonicalRunKey::BackgroundSync,
        }
    }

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
            Self::BackgroundSync => "background_sync",
        }
    }

    /// Whether this key takes one of [`FetchQueue`]'s VTOP page-fetch lanes. Composite runs
    /// (`FetchAll`, whose inner pages take lanes) and non-VTOP jobs (`Proof`) join the flight
    /// without occupying a lane or appearing in `running_pages`.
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

impl PartialEq for RunKey {
    fn eq(&self, other: &Self) -> bool {
        self.canonical() == other.canonical()
    }
}

impl Eq for RunKey {}

impl Hash for RunKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.canonical().hash(state);
    }
}

impl PartialOrd for RunKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RunKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.canonical().cmp(&other.canonical())
    }
}

impl fmt::Display for RunKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page {
                page,
                item,
                semester,
            } => {
                let item_display = match page {
                    PageId::CoursePageCourse {
                        course_id,
                        class_id,
                        insights,
                    } => {
                        let picked = class_id.as_deref().unwrap_or("");
                        let flag = u8::from(*insights);
                        format!("{course_id}/{picked}/{flag}")
                    }
                    _ => item.clone(),
                };
                write!(
                    f,
                    "{}/{}/{}",
                    page.name(),
                    item_display,
                    semester.as_deref().unwrap_or("null")
                )
            }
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
            Self::BackgroundSync => f.write_str("background_sync"),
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
    pub fn name(self) -> &'static str {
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

    pub fn source_weight(&self, source: RunSource) -> i64 {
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
    let waited_s = now.saturating_sub(ticket.at).max(0) / 1000;
    let age = waited_s
        .saturating_mul(config.age_weight)
        .min(MAX_AGE_BONUS);
    base.saturating_add(user)
        .saturating_add(shown)
        .saturating_add(waiters)
        .saturating_add(age)
}

/// One run of `key` started in `flow` at `at` (ms); `id` breaks ties deterministically.
/// `source`: the highest-priority caller source that started or joined this run;
/// `priority`: optional caller-supplied base priority overriding `source`'s weight;
/// `user`: a student asked for it (big priority bonus, never dropped);
/// `has_cache`: the page has a copy to keep showing if this one is dropped;
/// `waiters`: callers currently waiting on its result;
/// `logged`: its wait was logged as `queued`, so its start is logged too.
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

/// How a finished run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The run succeeded.
    Succeeded,
    /// The run failed because the network or VTOP was unreachable (halves lane limit for laned runs).
    Offline,
    /// The run failed for another reason, was dropped, or was cancelled.
    Failed,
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
    /// A page fetch in `flow` succeeded in `ms`.
    Fetched { flow: String, ms: i64 },
    /// Run `ticket_id` of `key` ended with [`Outcome`].
    Finished {
        ticket_id: u64,
        key: RunKey,
        flow: String,
        outcome: Outcome,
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
/// fetch times (ms), the lanes in use, the adaptive lane
/// `limit` and the `start` it was set from (0: not yet). [`FetchQueue::next`]
/// gives the state after an event and what to do about it; every event drops stale waiting runs
/// and starts the highest-priority waiting run while a lane is free.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FetchQueue {
    slots: BTreeMap<RunKey, Slot>,
    on_screen: BTreeMap<String, i32>,
    took: Vec<i64>,
    lanes: i32,
    limit: i32,
    start: i32,
    next_id: u64,
}

impl FetchQueue {
    /// Next monotonic ticket id to assign to a newly started run.
    pub const fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Current active lane limit (0 before the first event).
    pub const fn lanes(&self) -> i32 {
        self.lanes
    }

    /// Current slot state for `key`, if any.
    pub fn slot(&self, key: &RunKey) -> Option<&Slot> {
        self.slots.get(key)
    }

    /// All tracked key slots (read-only).
    pub fn slots(&self) -> &BTreeMap<RunKey, Slot> {
        &self.slots
    }

    /// Currently visible pages with positive screen counts (read-only).
    pub fn on_screen(&self) -> &BTreeMap<String, i32> {
        &self.on_screen
    }

    /// Recent fetch durations in milliseconds (read-only).
    pub fn recent_fetches(&self) -> &[i64] {
        &self.took
    }

    /// `key`'s run queued or running, if one is.
    pub fn active(&self, key: &RunKey) -> Option<&Ticket> {
        match self.slots.get(key)? {
            Slot::Queued { ticket, .. } | Slot::Running { ticket, .. } => Some(ticket),
            Slot::Cooldown { .. } => None,
        }
    }

    /// Whether `key`'s last run succeeded at most `ms` before `now`.
    pub fn succeeded_within(&self, key: &RunKey, ms: i64, now: i64) -> bool {
        if ms < 0 {
            return false;
        }
        self.slots
            .get(key)
            .and_then(Slot::succeeded_at)
            .is_some_and(|at| now >= at && now.saturating_sub(at) <= ms)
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
        self.limit = if grow {
            limit.saturating_add(1)
        } else {
            limit / 2
        };
        self.limit(config);
    }

    pub fn is_shown(&self, page: &str) -> bool {
        self.on_screen.contains_key(page)
    }

    /// Most of the last few fetches took over `slow_fetch_ms`.
    pub fn slow(&self, config: QueueConfig) -> bool {
        let mut took = self.took.clone();
        took.sort_unstable();
        let median = took
            .get(took.len().saturating_sub(1) / 2)
            .copied()
            .unwrap_or(0);
        median > config.slow_fetch_ms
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
                q.next_id = q.next_id.max(t.id.saturating_add(1));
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
                let n = q
                    .on_screen
                    .get(&page)
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(if on { 1 } else { -1 });
                if n <= 0 {
                    q.on_screen.remove(&page);
                } else {
                    q.on_screen.insert(page, n);
                }
                q.pump("", now, config)
            }
            QueueEvent::Fetched { flow, ms } => {
                let mut q = self;
                q.took.push(ms);
                let extra = q.took.len().saturating_sub(RECENT);
                q.took.drain(..extra);
                q.adapt(config, ms <= config.slow_fetch_ms);
                q.pump(&flow, now, config)
            }
            QueueEvent::Finished {
                ticket_id,
                key,
                flow,
                outcome,
            } => {
                let mine = self.active(&key).is_some_and(|t| t.id == ticket_id);
                let mut q = self;
                if mine && outcome == Outcome::Offline && key.uses_lane() {
                    q.adapt(config, false);
                }
                if mine {
                    let before = q.slots.get(&key).and_then(Slot::succeeded_at);
                    if outcome == Outcome::Succeeded {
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
        let want = q.limit(config);
        if want != q.lanes && q.lanes != 0 {
            let recent: Vec<String> = q.took.iter().map(i64::to_string).collect();
            effects.push(QueueEffect::Log {
                msg: "lanes",
                flow: flow.to_owned(),
                fields: vec![
                    ("from", q.lanes.to_string()),
                    ("to", want.to_string()),
                    ("limit", want.to_string()),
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
        // Drop stale off-screen cached automatic tickets. A backwards clock jump (`now < t.at`)
        // also drops them immediately so a ticket queued under a future timestamp never wedges in
        // the queue until wall time catches up; user-requested, uncached and on-screen runs stay.
        for t in waiting {
            if t.user
                || !t.has_cache
                || q.is_shown(t.page())
                || (now >= t.at && now.saturating_sub(t.at) <= config.queue_drop_ms)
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
                    ("waited_ms", now.saturating_sub(t.at).max(0).to_string()),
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
                        ("waited_ms", now.saturating_sub(t.at).max(0).to_string()),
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
mod tests;
