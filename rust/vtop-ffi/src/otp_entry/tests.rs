use super::*;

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
