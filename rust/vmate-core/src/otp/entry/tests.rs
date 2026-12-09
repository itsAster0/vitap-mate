use super::*;
use crate::otp::autofill::tests::{ISSUED, Lab};

fn run(entry: Entry, events: impl IntoIterator<Item = Event>) -> (Entry, Vec<Effect>) {
    let mut effects = Vec::new();
    let entry = events.into_iter().fold(entry, |entry, event| {
        let (entry, effect) = next(entry, event);
        effects.push(effect);
        entry
    });
    (entry, effects)
}

fn ticks(n: u32) -> impl Iterator<Item = Event> {
    (0..n).map(|_| Event::Tick)
}

#[test]
fn the_code_expires_and_with_autofill_asks_for_a_new_one_once() {
    let (entry, effects) = run(Entry::new(" ", 5), ticks(LIFETIME_S));
    assert_eq!(entry.message, EXPIRED_MESSAGE);
    assert!(entry.view().can_resend);
    assert!(effects.iter().all(|e| *e == Effect::None));

    let autofilled = next(
        Entry::new("x", 5),
        Event::Autofill {
            source: Some(OtpSource::Forwarding),
            gmail_reconnect: false,
        },
    )
    .0;
    let (entry, effects) = run(autofilled, ticks(LIFETIME_S));
    assert_eq!(effects.last(), Some(&Effect::Resend));
    let (entry, _) = run(
        entry,
        [Event::Resent { sent_at: Some(9) }]
            .into_iter()
            .chain(ticks(LIFETIME_S)),
    );
    assert_eq!((entry.issued_at, entry.round), (9, 1));
    assert!(
        entry.view().can_resend,
        "only the first round resends by itself"
    );
}

#[test]
fn a_typed_code_accepted_while_forwarding_is_noted_but_not_a_filled_one() {
    let typed = run(
        Entry::new("x", 5),
        [
            Event::Submit {
                code: "123456".into(),
            },
            Event::Accepted {
                gmail_picked: false,
            },
        ],
    );
    assert_eq!(typed.1[1], Effect::NoteTyped { at: 5 });
    assert!(typed.0.view().done);

    let filled = run(
        Entry::new("x", 5),
        [
            Event::Found {
                code: "123456".into(),
            },
            Event::Submit {
                code: "123456".into(),
            },
            Event::Accepted {
                gmail_picked: false,
            },
        ],
    );
    assert_eq!(
        filled.1,
        vec![Effect::Fill, Effect::Submit("123456".into()), Effect::None]
    );

    let gmail = run(
        Entry::new("x", 5),
        [
            Event::Submit {
                code: "123456".into(),
            },
            Event::Accepted { gmail_picked: true },
        ],
    );
    assert_eq!(gmail.1[1], Effect::None);
}

#[test]
fn a_turned_down_code_is_not_filled_again_and_an_expired_one_unlocks_resend() {
    let (entry, effects) = run(
        Entry::new("x", 5),
        [
            Event::Submit {
                code: "111111".into(),
            },
            Event::Rejected {
                reason: " ".into(),
                expired: false,
            },
            Event::Found {
                code: "111111".into(),
            },
            Event::Submit { code: "22".into() },
        ],
    );
    assert_eq!(
        entry.error.as_deref(),
        Some("VTOP didn't accept this code.")
    );
    assert_eq!(effects[2..], [Effect::None, Effect::None]);
    assert!(entry.view().takes_code);

    let (entry, _) = run(
        entry,
        [
            Event::Submit {
                code: "333333".into(),
            },
            Event::Rejected {
                reason: "Expired".into(),
                expired: true,
            },
        ],
    );
    assert!(entry.view().can_resend);
    assert_eq!(next(entry, Event::Resend).1, Effect::Resend);
}

#[test]
fn the_sheet_shows_what_autofill_watches_and_what_filled_the_code() {
    let watch = |source, gmail_reconnect| Event::Autofill {
        source,
        gmail_reconnect,
    };
    let (entry, _) = run(Entry::new("x", 5), [watch(Some(OtpSource::Gmail), false)]);
    assert_eq!(entry.view().source.as_deref(), Some("Watching your Gmail…"));
    assert!(entry.view().will_auto_resend);
    let (entry, _) = run(
        entry,
        [Event::Found {
            code: "123456".into(),
        }],
    );
    assert_eq!(entry.view().source.as_deref(), Some("From your Gmail"));
    let (entry, _) = run(entry, [Event::Unwatched]);
    assert_eq!(entry.view().source, None);

    let (entry, _) = run(Entry::new("x", 5), [watch(None, true)]);
    assert_eq!(entry.view().source.as_deref(), Some(RECONNECT_GMAIL));
    assert!(!entry.view().will_auto_resend);
}

/// Tells each auto-fill step.
struct Heard(async_channel::Sender<AutofillStep>);

impl OtpEntryListener for Heard {
    fn on_entry(&self, _view: OtpEntryView) {}
    fn on_autofill(&self, step: AutofillStep) {
        self.0.try_send(step).unwrap();
    }
}

/// The sheet for the lab's pending code, its steps, and auto-fill's wait between looks (ms).
fn sheet(lab: &Lab) -> (Arc<OtpEntry>, async_channel::Receiver<AutofillStep>, u64) {
    let (tell, steps) = async_channel::unbounded();
    let entry = OtpEntry::new("x".into(), ISSUED, Arc::new(Heard(tell)));
    let every = u64::try_from(lab.core.settings().tunable(TunableKey::OtpPoll)).unwrap() * 1000;
    (entry, steps, every)
}

fn autofill(lab: &Lab, entry: &Arc<OtpEntry>) {
    entry
        .clone()
        .autofill(lab.core.clone(), "test.autofill".into());
}

#[tokio::test]
async fn autofill_fills_the_code_its_second_look_finds() {
    let lab = Lab::new("sheet-second").await;
    lab.no_mail();
    lab.mail("m1", "123456");
    let (entry, steps, every) = sheet(&lab);
    autofill(&lab, &entry);
    assert_eq!(steps.recv().await, Ok(AutofillStep::Watching));
    lab.clock.wait_for_sleepers(1);
    assert_eq!(lab.looks(), 1);
    lab.clock.advance(every);
    let code = "123456".to_owned();
    assert_eq!(steps.recv().await, Ok(AutofillStep::Fill { code }));
    entry.stop();
}

#[tokio::test]
async fn autofill_skips_a_code_vtop_turned_down() {
    let lab = Lab::new("sheet-rejected").await;
    lab.mail("m1", "111111");
    lab.mail("m2", "222222");
    let (entry, steps, every) = sheet(&lab);
    let code = "111111".to_owned();
    entry.apply(Event::Submit { code });
    let reason = String::new();
    entry.apply(Event::Rejected {
        reason,
        expired: false,
    });
    autofill(&lab, &entry);
    assert_eq!(steps.recv().await, Ok(AutofillStep::Watching));
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(every);
    let code = "222222".to_owned();
    assert_eq!(steps.recv().await, Ok(AutofillStep::Fill { code }));
    entry.stop();
}

#[tokio::test]
async fn gmail_refusing_ends_autofill_and_has_settings_read_again() {
    let lab = Lab::new("sheet-refused").await;
    lab.gmail_refuses();
    let (entry, steps, _) = sheet(&lab);
    autofill(&lab, &entry);
    assert_eq!(steps.recv().await, Ok(AutofillStep::Watching));
    assert!(matches!(steps.recv().await, Ok(AutofillStep::Ended { .. })));
    assert!(entry.view().error.is_some());
    assert_eq!(lab.cleanups(), [PlatformCleanup::MailSourcesChanged]);
}

#[tokio::test]
async fn autofill_stops_once_the_code_expires() {
    let lab = Lab::new("sheet-expired").await;
    let (entry, steps, every) = sheet(&lab);
    autofill(&lab, &entry);
    assert_eq!(steps.recv().await, Ok(AutofillStep::Watching));
    lab.clock.wait_for_sleepers(1);
    for _ in 0..LIFETIME_S {
        entry.apply(Event::Tick);
    }
    lab.clock.advance(every);
    // Expiring asked VTOP for a new code: the next round watches for it, so the sheet stays shut.
    assert_eq!(steps.recv().await, Ok(AutofillStep::Ended { open: false }));
    assert!(lab.cleanups().is_empty());
}

#[test]
fn panicking_otp_listener_does_not_unwind() {
    struct Panicking;
    impl OtpEntryListener for Panicking {
        fn on_entry(&self, _view: OtpEntryView) {
            panic!("kotlin on_entry threw");
        }
        fn on_autofill(&self, _step: AutofillStep) {
            panic!("kotlin on_autofill threw");
        }
    }
    let entry = OtpEntry::new("x".into(), 10, Arc::new(Panicking));
    entry.apply(Event::Tick);
    entry.tell_autofill(AutofillStep::Watching);
}

#[test]
fn concurrent_and_reentrant_apply_delivers_views_in_strict_transition_order() {
    let seen = Arc::new(Mutex::new(Vec::<(u32, bool)>::new()));
    let entry_slot: Arc<Mutex<Option<Arc<OtpEntry>>>> = Arc::default();
    let seen_clone = seen.clone();
    let slot_clone = entry_slot.clone();

    struct ReentrantOrder {
        seen: Arc<Mutex<Vec<(u32, bool)>>>,
        entry: Arc<Mutex<Option<Arc<OtpEntry>>>>,
    }
    impl OtpEntryListener for ReentrantOrder {
        fn on_entry(&self, view: OtpEntryView) {
            self.seen.lock().unwrap().push((view.remaining, view.done));
            // On the first tick, re-enter apply(Accepted) from inside on_entry: it must be
            // queued behind the first view and never delivered before it or deadlock.
            if view.remaining == LIFETIME_S - 1
                && let Some(entry) = self.entry.lock().unwrap().as_ref().cloned()
            {
                entry.apply(Event::Accepted { gmail_picked: true });
            }
        }
        fn on_autofill(&self, _step: AutofillStep) {}
    }

    let entry = OtpEntry::new(
        "x".into(),
        10,
        Arc::new(ReentrantOrder {
            seen: seen_clone,
            entry: slot_clone,
        }),
    );
    *entry_slot.lock().unwrap() = Some(entry.clone());
    entry.apply(Event::Tick);

    assert_eq!(
        *seen.lock().unwrap(),
        vec![(LIFETIME_S - 1, false), (0, true)]
    );
}

#[tokio::test]
async fn submit_accepts_ten_char_symbol_otp() {
    let lab = Lab::new("sheet-symbol-otp").await;
    lab.takes_code();
    let (entry, _steps, _every) = sheet(&lab);
    let accepted = entry
        .submit(lab.core.clone(), "test.submit".into(), "jut94h+J*N".into())
        .await
        .unwrap();
    assert!(accepted);
    assert!(entry.view().done);
    assert_eq!(lab.sent(), (vec!["jut94h+J*N".to_owned()], 0));
    assert!(otp_code_is_valid(" jut94h+J*N ".into()));
    assert!(!otp_code_is_valid("123".into()));
    assert_eq!(otp_code_max_len(), 64);
}

#[tokio::test]
async fn manual_resend_restarts_countdown_without_deadlocking() {
    let lab = Lab::new("sheet-manual-resend").await;
    lab.resends();
    let (entry, _steps, _every) = sheet(&lab);
    entry
        .clone()
        .start(lab.core.clone(), "fetch_otp.resend_otp".into());
    for _ in 0..LIFETIME_S {
        entry.apply(Event::Tick);
    }
    assert!(entry.view().can_resend);

    assert!(
        entry
            .resend(lab.core.clone(), "fetch_otp.resend_otp".into())
            .await
    );
    assert_eq!(entry.view().remaining, LIFETIME_S);
    assert_eq!(entry.view().round, 1);
    assert_eq!(lab.sent(), (Vec::new(), 1));
    entry.stop();
}
