//! Each connected-app session request's lifecycle on this phone, with no I/O and the time passed
//! in: notified while the app is away, answered once (one attempt at a time), then done. Done
//! requests stay a while past expiry, so a late duplicate (FCM, `sessions:pending`, a tap) is
//! ignored instead of asked again.

use std::collections::{BTreeMap, HashMap};

/// The server's lifetime for a session request (`REQUEST_TIMEOUT_SECS`), for one that came
/// without an expiry.
pub const TTL_MS: i64 = 120_000;
/// How long a finished request is kept past its expiry to absorb late duplicates.
pub const GRACE_MS: i64 = 30_000;

/// The longest a request's notification stays up.
const NOTIFY_TIMEOUT_MS: i64 = 60_000;
/// A notification id range of its own, so session requests never collide with the account's or
/// live updates' notifications.
const NOTIFICATION_BASE: i32 = 0x4000_0000;
const NOTIFICATION_MASK: i32 = 0x0fff_ffff;
/// Below this an FCM time is in seconds, not ms.
const SECONDS_BELOW: i64 = 10_000_000_000;

/// Kind of connected app access key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum KeyKind {
    Mcp,
    Browser,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AskerIp {
    pub address: String,
    /// The key used this address before (one of its last two).
    pub seen: bool,
}

/// The key that asked for a session, and from where: the approve sheet and the notification
/// show it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HandoverAsker {
    /// The key's name ("Chrome on MacBook", "Claude").
    pub key_label: String,
    pub via: KeyKind,
    /// The address it asked from (an AI app's as our engine saw it on `/mcp`); None when the
    /// server didn't see one.
    pub ip: Option<AskerIp>,
}

/// What the approve sheet asks about: a connected app's request for this phone's session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HandoverAsk {
    pub request_id: String,
    /// None when the server no longer lists the request or didn't say.
    pub asker: Option<HandoverAsker>,
    /// Unix ms; None when the server didn't say.
    pub asked_at: Option<i64>,
    /// Unix ms; None when the server no longer lists the request.
    pub expires_at: Option<i64>,
    /// The host the session goes through ("vmate.aster0.dev").
    pub server: String,
}

/// How an approved answer is going, for its notification and the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum HandoverStatus {
    /// The student said yes (or ticked "don't ask again" in Connected apps): checking the VTOP
    /// session, signing in again if it expired, and sending it.
    Fetching { asker: Option<HandoverAsker> },
    /// The server took the session.
    Sent,
    /// It couldn't be sent; `reason` is for the student.
    Failed { reason: String },
}

/// What reached the phone about connected apps' session requests.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum HandoverEvent {
    /// FCM's `vtop_cookie_request`, its `data` as sent; `foreground` while the app is on screen.
    Pushed {
        data: HashMap<String, String>,
        foreground: bool,
    },
    /// A request `sessions:pending` lists (unix ms).
    Listed {
        request_id: String,
        expires_at: i64,
        foreground: bool,
        asker: Option<HandoverAsker>,
    },
    /// Its notification was tapped; the expiry the notification kept, if any (unix ms).
    Tapped {
        request_id: String,
        expires_at: Option<i64>,
    },
    /// The app came on screen.
    Shown,
}

/// What the platform does next, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum HandoverEffect {
    /// Post the request's notification (its tap brings [`HandoverEvent::Tapped`]); it times out
    /// after `timeout_ms` (by `expires_at`, unix ms, within a minute) and names `asker` when known.
    Notify {
        request_id: String,
        notification_id: i32,
        expires_at: i64,
        timeout_ms: i64,
        asker: Option<HandoverAsker>,
    },
    /// Take a notification down.
    Cancel { notification_id: i32 },
    /// Answer off the main thread.
    Answer { request_id: String, attempt: u64 },
}

/// One request's phase; every time is unix ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Its notification is up, waiting for a tap or the app coming on screen.
    Notified { expires_at: i64 },
    /// Attempt `attempt` checks the session, asks the student and sends the answer.
    Answering { expires_at: i64, attempt: u64 },
    /// Answered, timed out or expired.
    Done { expires_at: i64 },
}

impl Request {
    fn expires_at(self) -> i64 {
        match self {
            Self::Notified { expires_at }
            | Self::Answering { expires_at, .. }
            | Self::Done { expires_at } => expires_at,
        }
    }
}

/// How a request reached the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// With the app away (FCM).
    Away,
    /// With the app on screen (FCM or `sessions:pending`).
    Shown,
    /// Its notification was tapped.
    Tapped,
}

/// What happens to the request [`Board::start`] was asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Run,
    /// Another attempt has it, or it is done.
    Stale,
    /// It expired before the attempt began: done, with nothing sent.
    Expired,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Board {
    requests: BTreeMap<String, Request>,
    last_attempt: u64,
}

impl Board {
    /// Handles a [`HandoverEvent`] at `now` (unix ms), returning the ordered effects and the
    /// event's log kind label.
    pub fn handle_event(
        &mut self,
        event: HandoverEvent,
        now: i64,
    ) -> (&'static str, Vec<HandoverEffect>) {
        let wake = |foreground: bool| if foreground { Wake::Shown } else { Wake::Away };
        let (kind, asker, effects) = match event {
            HandoverEvent::Pushed { data, foreground } => (
                "pushed",
                push_asker(&data),
                match data.get("requestId").filter(|id| !id.trim().is_empty()) {
                    Some(id) => self.arrived(id, push_expiry(&data), wake(foreground), now),
                    None => Vec::new(),
                },
            ),
            HandoverEvent::Listed {
                request_id,
                expires_at,
                foreground,
                asker,
            } => (
                "listed",
                asker,
                self.arrived(&request_id, Some(expires_at), wake(foreground), now),
            ),
            HandoverEvent::Tapped {
                request_id,
                expires_at,
            } => (
                "tapped",
                None,
                self.arrived(&request_id, expires_at, Wake::Tapped, now),
            ),
            HandoverEvent::Shown => ("shown", None, self.shown(now)),
        };
        let effects = effects
            .into_iter()
            .map(|effect| match effect {
                HandoverEffect::Notify {
                    request_id,
                    notification_id,
                    expires_at,
                    timeout_ms,
                    asker: None,
                } => HandoverEffect::Notify {
                    request_id,
                    notification_id,
                    expires_at,
                    timeout_ms,
                    asker: asker.clone(),
                },
                effect => effect,
            })
            .collect();
        (kind, effects)
    }

    /// A request arrived as `wake` says, expiring at `expires_at` (unix ms; when absent, as the
    /// board knew it, else `TTL_MS` from `now`).
    pub fn arrived(
        &mut self,
        id: &str,
        expires_at: Option<i64>,
        wake: Wake,
        now: i64,
    ) -> Vec<HandoverEffect> {
        // Read before pruning, so a late tap with no expiry on a pruned request still knows it.
        let before = self.requests.get(id).copied();
        let mut effects = self.prune(now);
        let expiry = expires_at
            .or(before.map(Request::expires_at))
            .unwrap_or(now + TTL_MS);
        let cancel = HandoverEffect::Cancel {
            notification_id: notification_id(id),
        };
        let answer = wake != Wake::Away;
        match self.requests.get(id).copied() {
            Some(Request::Done { .. } | Request::Answering { .. }) => {
                if wake == Wake::Tapped || matches!(before, Some(Request::Notified { .. })) {
                    push(&mut effects, cancel);
                }
            }
            Some(Request::Notified { .. }) | None if expiry <= now => {
                if self.requests.contains_key(id) {
                    self.expire(id, expiry, now);
                }
                push(&mut effects, cancel);
            }
            Some(Request::Notified { .. }) | None if answer => {
                push(&mut effects, cancel);
                effects.push(self.answer(id, expiry));
            }
            Some(Request::Notified {
                expires_at: notified,
            }) => {
                if expiry < notified {
                    self.requests
                        .insert(id.into(), Request::Notified { expires_at: expiry });
                }
            }
            None => {
                self.requests
                    .insert(id.into(), Request::Notified { expires_at: expiry });
                effects.push(HandoverEffect::Notify {
                    request_id: id.into(),
                    notification_id: notification_id(id),
                    expires_at: expiry,
                    timeout_ms: (expiry - now).clamp(1_000, NOTIFY_TIMEOUT_MS),
                    asker: None,
                });
            }
        }
        effects
    }

    /// The app came on screen: every notified request is answered, and expired ones' notifications
    /// go.
    pub fn shown(&mut self, now: i64) -> Vec<HandoverEffect> {
        let mut effects = self.prune(now);
        let notified: Vec<(String, i64)> = self
            .requests
            .iter()
            .filter_map(|(id, request)| match request {
                Request::Notified { expires_at } => Some((id.clone(), *expires_at)),
                _ => None,
            })
            .collect();
        for (id, expires_at) in notified {
            push(
                &mut effects,
                HandoverEffect::Cancel {
                    notification_id: notification_id(&id),
                },
            );
            effects.push(self.answer(&id, expires_at));
        }
        effects
    }

    /// Attempt `attempt` of `id` is about to send: only while it holds the request, and before
    /// it expired.
    pub fn start(&mut self, id: &str, attempt: u64, now: i64) -> Start {
        match self.requests.get(id) {
            Some(&Request::Answering {
                expires_at,
                attempt: holder,
            }) if holder == attempt => {
                if now < expires_at {
                    Start::Run
                } else {
                    self.finish(id, attempt, now);
                    Start::Expired
                }
            }
            _ => {
                self.prune(now);
                Start::Stale
            }
        }
    }

    /// Attempt `attempt` of `id` sent its answer (the session, why not, or that it timed out):
    /// done. False when it no longer held the request.
    pub fn finish(&mut self, id: &str, attempt: u64, now: i64) -> bool {
        let held = self.held(id, attempt);
        if let Some(expires_at) = held {
            self.expire(id, expires_at, now);
        }
        self.prune(now);
        held.is_some()
    }

    /// Attempt `attempt` of `id` was dropped before it answered (the app cancelled it): a request
    /// still live can be answered again; an expired one is done.
    pub fn abandon(&mut self, id: &str, attempt: u64, now: i64) {
        if let Some(expires_at) = self.held(id, attempt) {
            if now >= expires_at {
                self.expire(id, expires_at, now);
            } else {
                self.requests.remove(id);
            }
        }
        self.prune(now);
    }

    pub fn get(&self, id: &str) -> Option<Request> {
        self.requests.get(id).copied()
    }

    pub fn len(&self) -> usize {
        self.requests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }

    fn held(&self, id: &str, attempt: u64) -> Option<i64> {
        match self.requests.get(id) {
            Some(&Request::Answering {
                expires_at,
                attempt: holder,
            }) if holder == attempt => Some(expires_at),
            _ => None,
        }
    }

    fn answer(&mut self, id: &str, expires_at: i64) -> HandoverEffect {
        self.last_attempt += 1;
        let attempt = self.last_attempt;
        self.requests.insert(
            id.into(),
            Request::Answering {
                expires_at,
                attempt,
            },
        );
        HandoverEffect::Answer {
            request_id: id.into(),
            attempt,
        }
    }

    /// Done, kept until its grace ends; past it, forgotten.
    fn expire(&mut self, id: &str, expires_at: i64, now: i64) {
        if now < expires_at + GRACE_MS {
            self.requests
                .insert(id.into(), Request::Done { expires_at });
        } else {
            self.requests.remove(id);
        }
    }

    /// Forgets done requests past their grace and ends notified ones past expiry, cancelling
    /// their notifications. Answering ones end only with their attempt.
    fn prune(&mut self, now: i64) -> Vec<HandoverEffect> {
        let mut effects = Vec::new();
        let mut expired = Vec::new();
        self.requests.retain(|id, request| match *request {
            Request::Done { expires_at } => now < expires_at + GRACE_MS,
            Request::Notified { expires_at } if now >= expires_at => {
                expired.push(id.clone());
                effects.push(HandoverEffect::Cancel {
                    notification_id: notification_id(id),
                });
                now < expires_at + GRACE_MS
            }
            Request::Notified { .. } | Request::Answering { .. } => true,
        });
        for id in expired {
            if let Some(request) = self.requests.get_mut(&id) {
                *request = Request::Done {
                    expires_at: request.expires_at(),
                };
            }
        }
        effects
    }
}

/// `effect`, unless already there.
fn push(effects: &mut Vec<HandoverEffect>, effect: HandoverEffect) {
    if !effects.contains(&effect) {
        effects.push(effect);
    }
}

/// The request's Android notification id (and its tap's PendingIntent code): stable per request,
/// from Java's `String.hashCode`, so a notification an older app posted is still cancelled.
pub fn notification_id(id: &str) -> i32 {
    let hash = id.encode_utf16().fold(0i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    });
    NOTIFICATION_BASE + (hash & NOTIFICATION_MASK)
}

/// The request's expiry (unix ms) from FCM's `data`: `expiresAt`, else `at` plus the server's
/// lifetime for a request; either in seconds or ms. None without either.
pub fn push_expiry(data: &HashMap<String, String>) -> Option<i64> {
    let time = |key: &str| {
        let raw = data.get(key)?.parse::<i64>().ok().filter(|raw| *raw > 0)?;
        Some(if raw < SECONDS_BELOW { raw * 1000 } else { raw })
    };
    time("expiresAt").or_else(|| Some(time("at")? + TTL_MS))
}

/// Who asked, from FCM's `data` (strings only): `keyLabel` and `keyVia`, then `ip` and `ipSeen`.
/// None without a label.
pub fn push_asker(data: &HashMap<String, String>) -> Option<HandoverAsker> {
    let key_label = data
        .get("keyLabel")
        .map(|label| label.trim())
        .filter(|label| !label.is_empty())?;
    let via = match data.get("keyVia").map(String::as_str) {
        Some("mcp") => KeyKind::Mcp,
        _ => KeyKind::Browser,
    };
    let ip = data
        .get("ip")
        .map(|ip| ip.trim())
        .filter(|ip| !ip.is_empty())
        .map(|address| AskerIp {
            address: address.into(),
            seen: data.get("ipSeen").is_some_and(|seen| seen == "1"),
        });
    Some(HandoverAsker {
        key_label: key_label.into(),
        via,
        ip,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cancel(id: &str) -> HandoverEffect {
        HandoverEffect::Cancel {
            notification_id: notification_id(id),
        }
    }

    fn notify(id: &str, expires_at: i64, timeout_ms: i64) -> HandoverEffect {
        HandoverEffect::Notify {
            request_id: id.into(),
            notification_id: notification_id(id),
            expires_at,
            timeout_ms,
            asker: None,
        }
    }

    fn answer_of(effects: &[HandoverEffect], id: &str) -> u64 {
        let answers: Vec<u64> = effects
            .iter()
            .filter_map(|effect| match effect {
                HandoverEffect::Answer {
                    request_id,
                    attempt,
                } if request_id == id => Some(*attempt),
                _ => None,
            })
            .collect();
        assert_eq!(answers.len(), 1, "{effects:?}");
        answers[0]
    }

    fn data(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn expired_requests_are_dropped_before_notifying_or_answering() {
        let mut board = Board::default();
        let away = board.arrived("req-past", Some(9_999), Wake::Away, 10_000);
        assert_eq!(away, [cancel("req-past")]);
        assert_eq!(board.get("req-past"), None);

        let shown = board.arrived("req-now", Some(10_000), Wake::Shown, 10_000);
        assert_eq!(shown, [cancel("req-now")]);
        assert_eq!(board.len(), 0);
    }

    #[test]
    fn a_notified_request_is_answered_once_the_app_shows() {
        let mut board = Board::default();
        let first = board.arrived("req-1", Some(60_000), Wake::Away, 1_000);
        assert_eq!(first, [notify("req-1", 60_000, 59_000)]);
        assert_eq!(
            board.get("req-1"),
            Some(Request::Notified { expires_at: 60_000 })
        );
        assert_eq!(board.arrived("req-1", Some(60_000), Wake::Away, 1_000), []);

        let shown = board.shown(1_000);
        let attempt = answer_of(&shown, "req-1");
        assert_eq!(shown[0], cancel("req-1"));
        assert_eq!(
            board.get("req-1"),
            Some(Request::Answering {
                expires_at: 60_000,
                attempt,
            })
        );

        assert_eq!(board.shown(1_000), []);
        assert_eq!(board.arrived("req-1", Some(60_000), Wake::Shown, 1_000), []);
        assert_eq!(
            board.arrived("req-1", None, Wake::Tapped, 1_000),
            [cancel("req-1")]
        );

        assert!(board.finish("req-1", attempt, 1_000));
        assert_eq!(
            board.get("req-1"),
            Some(Request::Done { expires_at: 60_000 })
        );
        assert_eq!(board.arrived("req-1", Some(60_000), Wake::Shown, 1_000), []);
        assert_eq!(board.arrived("req-1", Some(60_000), Wake::Away, 1_000), []);
        assert_eq!(
            board.arrived("req-1", None, Wake::Tapped, 1_000),
            [cancel("req-1")]
        );
    }

    #[test]
    fn a_tap_answers_a_notified_request_with_its_known_expiry() {
        let mut board = Board::default();
        board.arrived("req-tap", Some(50_000), Wake::Away, 1_000);

        let tap = board.arrived("req-tap", None, Wake::Away, 1_000);
        assert_eq!(tap, []);
        let tap = board.arrived("req-tap", None, Wake::Tapped, 1_000);
        let attempt = answer_of(&tap, "req-tap");
        assert_eq!(tap[0], cancel("req-tap"));
        assert_eq!(
            board.get("req-tap"),
            Some(Request::Answering {
                expires_at: 50_000,
                attempt,
            })
        );
        assert_eq!(
            board.arrived("req-tap", Some(50_000), Wake::Shown, 1_000),
            []
        );
        assert_eq!(board.shown(1_000), []);
    }

    #[test]
    fn on_screen_a_request_is_answered_at_once_and_its_listing_ignored() {
        let mut board = Board::default();
        let fcm = board.arrived("req-fg", Some(121_000), Wake::Shown, 1_000);
        let attempt = answer_of(&fcm, "req-fg");
        assert_eq!(
            board.get("req-fg"),
            Some(Request::Answering {
                expires_at: 121_000,
                attempt,
            })
        );
        assert_eq!(
            board.arrived("req-fg", Some(120_000), Wake::Shown, 1_000),
            []
        );
    }

    #[test]
    fn a_request_without_an_expiry_gets_the_servers_lifetime() {
        let mut board = Board::default();
        assert_eq!(
            board.arrived("req", None, Wake::Away, 1_000),
            [notify("req", 1_000 + TTL_MS, 60_000)]
        );
        board.arrived("req", Some(5_000), Wake::Away, 1_000);
        assert_eq!(
            board.get("req"),
            Some(Request::Notified { expires_at: 5_000 })
        );
    }

    #[test]
    fn a_notified_request_that_expired_is_dropped_and_its_notification_goes() {
        let mut board = Board::default();

        board.arrived("req-tap", Some(5_000), Wake::Away, 1_000);
        let tap = board.arrived("req-tap", None, Wake::Tapped, 5_000);
        assert_eq!(tap, [cancel("req-tap")]);
        assert_eq!(
            board.get("req-tap"),
            Some(Request::Done { expires_at: 5_000 })
        );

        board.arrived("req-shown", Some(6_000), Wake::Away, 1_000);
        assert_eq!(board.shown(6_000), [cancel("req-shown")]);

        board.arrived("req-late", Some(7_000), Wake::Away, 1_000);
        let late = board.arrived("req-late", None, Wake::Tapped, 7_000 + GRACE_MS + 50_000);
        assert_eq!(late, [cancel("req-late")]);
        assert_eq!(board.get("req-late"), None);
    }

    #[test]
    fn only_the_attempt_holding_a_request_finishes_it() {
        let mut board = Board::default();
        let a = answer_of(
            &board.arrived("req-a", Some(60_000), Wake::Shown, 1_000),
            "req-a",
        );
        assert!(!board.finish("req-a", a + 99, 1_000));
        assert!(board.finish("req-a", a, 1_000));
        assert!(!board.finish("req-a", a, 1_000));
        assert_eq!(board.start("req-a", a, 1_000), Start::Stale);
        assert_eq!(
            board.get("req-a"),
            Some(Request::Done { expires_at: 60_000 })
        );
    }

    #[test]
    fn an_attempt_starting_after_expiry_sends_nothing() {
        let mut board = Board::default();
        let late = answer_of(
            &board.arrived("req-late", Some(10_000), Wake::Shown, 9_500),
            "req-late",
        );
        assert_eq!(board.start("req-late", late, 9_999), Start::Run);
        assert_eq!(board.start("req-late", late, 10_000), Start::Expired);
        assert_eq!(
            board.get("req-late"),
            Some(Request::Done { expires_at: 10_000 })
        );
    }

    #[test]
    fn an_abandoned_attempt_frees_a_live_request_and_ends_an_expired_one() {
        let mut board = Board::default();
        let live = answer_of(
            &board.arrived("req-live", Some(10_000), Wake::Shown, 1_000),
            "req-live",
        );
        board.abandon("req-live", live + 1, 1_000);
        assert!(board.get("req-live").is_some());
        board.abandon("req-live", live, 1_000);
        assert_eq!(board.get("req-live"), None);
        let again = board.arrived("req-live", Some(10_000), Wake::Shown, 1_000);
        assert!(answer_of(&again, "req-live") > live);

        let expired = answer_of(
            &board.arrived("req-old", Some(10_000), Wake::Shown, 1_000),
            "req-old",
        );
        board.abandon("req-old", expired, 10_000);
        assert_eq!(
            board.get("req-old"),
            Some(Request::Done { expires_at: 10_000 })
        );
    }

    #[test]
    fn done_requests_are_forgotten_after_their_grace() {
        let mut board = Board::default();
        for i in 1..=20 {
            let id = format!("done-{i}");
            let attempt = answer_of(&board.arrived(&id, Some(10_000), Wake::Shown, 1_000), &id);
            assert!(board.finish(&id, attempt, 1_000));
        }
        let active = answer_of(
            &board.arrived("active", Some(10_000), Wake::Shown, 1_000),
            "active",
        );
        board.arrived("notified", Some(10_000), Wake::Away, 1_000);
        assert_eq!(board.len(), 22);

        assert_eq!(board.shown(12_000), [cancel("notified")]);
        assert_eq!(board.len(), 22);
        assert_eq!(
            board.get("notified"),
            Some(Request::Done { expires_at: 10_000 })
        );

        assert_eq!(board.shown(10_000 + GRACE_MS), []);
        assert_eq!(board.len(), 1);
        assert_eq!(
            board.get("active"),
            Some(Request::Answering {
                expires_at: 10_000,
                attempt: active,
            })
        );
        assert!(board.finish("active", active, 10_000 + GRACE_MS));
        assert_eq!(board.len(), 0);
    }

    #[test]
    fn notification_ids_are_javas_string_hash_in_their_own_range() {
        assert_eq!(notification_id("ab"), 0x4000_0000 + 3105);
        let long = notification_id("req-alpha-0123456789");
        assert!((0x4000_0000..=0x4fff_ffff).contains(&long));
        assert_eq!(notification_id("req-alpha"), notification_id("req-alpha"));
        assert_ne!(notification_id("req-alpha"), notification_id("req-beta"));
    }

    #[test]
    fn fcm_expiry_takes_seconds_or_ms_and_falls_back_to_at() {
        assert_eq!(
            push_expiry(&data(&[("expiresAt", "1700000120000")])),
            Some(1_700_000_120_000)
        );
        assert_eq!(
            push_expiry(&data(&[("expiresAt", "1700000120")])),
            Some(1_700_000_120_000)
        );
        assert_eq!(
            push_expiry(&data(&[("at", "1700000000")])),
            Some(1_700_000_000_000 + TTL_MS)
        );
        assert_eq!(push_expiry(&data(&[("kind", "vtop_cookie_request")])), None);
        assert_eq!(push_expiry(&data(&[("at", "not-a-number")])), None);
    }

    #[test]
    fn handle_event_names_who_asked_and_ignores_blank_request_id() {
        let mut board = Board::default();
        let push = data(&[
            ("requestId", "req-a"),
            ("expiresAt", "4102444800000"),
            ("keyLabel", "Chrome on MacBook"),
            ("keyVia", "extension"),
            ("ip", "203.0.113.7"),
            ("ipSeen", "1"),
        ]);
        let (kind, effects) = board.handle_event(
            HandoverEvent::Pushed {
                data: push,
                foreground: false,
            },
            1_000,
        );
        assert_eq!(kind, "pushed");
        assert_eq!(
            effects,
            [HandoverEffect::Notify {
                request_id: "req-a".into(),
                notification_id: notification_id("req-a"),
                expires_at: 4_102_444_800_000,
                timeout_ms: 60_000,
                asker: Some(HandoverAsker {
                    key_label: "Chrome on MacBook".into(),
                    via: KeyKind::Browser,
                    ip: Some(AskerIp {
                        address: "203.0.113.7".into(),
                        seen: true,
                    }),
                }),
            }]
        );
        let (_, empty) = board.handle_event(
            HandoverEvent::Pushed {
                data: data(&[("requestId", "   ")]),
                foreground: true,
            },
            1_000,
        );
        assert!(empty.is_empty());
        assert_eq!(
            push_asker(&data(&[("keyLabel", "Claude"), ("keyVia", "mcp")])),
            Some(HandoverAsker {
                key_label: "Claude".into(),
                via: KeyKind::Mcp,
                ip: None,
            })
        );
        assert_eq!(push_asker(&data(&[("ip", "203.0.113.7")])), None);
    }
}
