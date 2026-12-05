use vtop_proto::outing::offered;
use vtop_proto::types::{
    GeneralOutingData, GeneralOutingRecord, OutingOption, OutingStudent, WeekendOutingData,
    WeekendOutingRecord,
};

use super::form::{
    default_return, earliest_leaving, general_check, trip_length, weekend_check, weekend_dates,
};
use super::time::{
    clock, list_days, outing_date, outing_time, short_clock, short_date, slot_label, time_slot,
};
use super::view::{general_request, upcoming};
use super::*;

fn day(date: &str) -> i32 {
    records::epoch_day(date).unwrap()
}

fn general_record(
    from: (&str, &str),
    to: (&str, &str),
    status: &str,
    pass: &str,
    cancel: &str,
) -> GeneralOutingRecord {
    GeneralOutingRecord {
        serial: "1".into(),
        place: "Home ".into(),
        purpose: "Visit".into(),
        from_date: from.0.into(),
        from_time: from.1.into(),
        to_date: to.0.into(),
        to_time: to.1.into(),
        status: status.into(),
        pass_id: pass.into(),
        cancel_id: cancel.into(),
    }
}

fn general_data(records: Vec<GeneralOutingRecord>) -> GeneralOutingData {
    GeneralOutingData {
        student: Some(OutingStudent {
            registration_number: "22BCE0001".into(),
            hostel_block: "MH-2".into(),
            room_number: "911".into(),
            ..OutingStudent::default()
        }),
        notice: String::new(),
        records,
        out_hours: (6..=22).collect(),
        in_hours: (6..=20).collect(),
        place_max_length: 20,
        purpose_max_length: 25,
        max_days_ahead: 30,
        max_days_away: 15,
        update_time: 5,
    }
}

fn rules() -> GeneralOutingRules {
    GeneralOutingRules::new(OutingKind::General, &general_data(Vec::new()))
}

fn when(lines: &[OutingWhen]) -> Vec<(Option<&str>, &str)> {
    lines
        .iter()
        .map(|w| (w.label.as_deref(), w.text.as_str()))
        .collect()
}

#[test]
fn general_requests_are_dated_labelled_and_sorted() {
    // Friday 6 Nov 2026, 10:00 in India.
    let now = (day("2026-11-06"), 600);
    let records = vec![
        general_record(
            ("2026-10-17", "11:30 AM"),
            ("2026-10-21", "08:00 PM"),
            "Leave Request Accepted",
            "L2",
            "",
        ),
        general_record(
            ("2026-11-07", "09:00 AM"),
            ("2026-11-07", "06:00 PM"),
            "Waiting for Mentor's Approval",
            "",
            "L1",
        ),
        general_record(
            ("2026-11-09", "09:00 AM"),
            ("2026-11-09", ""),
            "Rejected by warden",
            "",
            "",
        ),
    ];
    let outing = GeneralOuting::new(OutingKind::General, general_data(records.clone()), now);
    // A request keeps its key whatever order VTOP lists the rows in; a repeat is told apart.
    let keys = |o: &GeneralOuting| o.requests.iter().map(|r| r.key.clone()).collect::<Vec<_>>();
    let reversed = records.iter().rev().cloned().collect();
    assert_eq!(
        keys(&outing),
        keys(&GeneralOuting::new(
            OutingKind::General,
            general_data(reversed),
            now
        ))
    );
    let mut twice = records.clone();
    twice.push(records[0].clone());
    let twice = keys(&GeneralOuting::new(
        OutingKind::General,
        general_data(twice),
        now,
    ));
    assert_eq!(
        twice.iter().collect::<std::collections::HashSet<_>>().len(),
        4
    );
    assert!(outing.open);
    assert_eq!(outing.hostel.as_deref(), Some("MH-2 · Room 911"));
    assert_eq!((outing.first_day, outing.last_day), (now.0, now.0 + 30));
    assert_eq!(outing.out_window.as_deref(), Some("6:00 AM – 10:00 PM"));
    let facts: Vec<_> = outing
        .facts
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Apply", "24 h – 30 days ahead"),
            ("Stay", "Up to 15 days"),
            ("Leave", "6 AM – 10 PM"),
            ("Back by", "8 PM")
        ]
    );

    let [rejected, pending, accepted] = outing.requests.as_slice() else {
        panic!("three requests");
    };
    // Newest first.
    assert_eq!(rejected.standing, OutingStanding::Rejected);
    assert_eq!(rejected.highlight, None);
    assert_eq!(when(&rejected.when), [(None, "Mon 9 Nov, 9:00 AM")]);

    assert_eq!(
        (pending.standing, pending.status_label.as_str()),
        (OutingStanding::Pending, "PENDING")
    );
    assert_eq!(pending.highlight.as_deref(), Some("TOMORROW"));
    assert_eq!(pending.cancel_id.as_deref(), Some("L1"));
    assert_eq!(pending.pass_id, None);
    assert_eq!(pending.place, "Home");
    assert_eq!(
        when(&pending.when),
        [
            (None, "Sat 7 Nov, 9:00 AM – 6:00 PM"),
            (Some("Away"), "9 h")
        ]
    );

    assert_eq!(accepted.standing, OutingStanding::Approved);
    assert_eq!(accepted.highlight, None);
    assert_eq!(accepted.pass_id.as_deref(), Some("L2"));
    assert_eq!(
        when(&accepted.when),
        [
            (Some("Out"), "Sat 17 Oct, 11:30 AM"),
            (Some("Back"), "Wed 21 Oct, 8:00 PM"),
            (Some("Away"), "4 days")
        ]
    );
}

#[test]
fn trips_under_way_and_odd_dates() {
    let now = (day("2026-11-06"), 600);
    let (_, out) = general_request(
        OutingKind::General,
        &general_record(
            ("2026-11-05", "09:00 AM"),
            ("2026-11-08", ""),
            "Accepted",
            "",
            "",
        ),
        now,
    );
    assert_eq!(out.highlight.as_deref(), Some("OUT NOW"));
    let (at, odd) = general_request(
        OutingKind::General,
        &general_record(("soon", "x"), ("later", ""), "Something", "", ""),
        now,
    );
    assert_eq!(at, 0);
    assert_eq!(odd.status_label, "SOMETHING");
    assert_eq!(
        when(&odd.when),
        [(Some("Out"), "soon x"), (Some("Back"), "later ")]
    );
    assert_eq!(
        upcoming(
            i64::from(now.0 + 3) * 1440,
            i64::from(now.0 + 4) * 1440,
            now
        )
        .as_deref(),
        Some("IN 3 DAYS")
    );
    assert_eq!(short_date(day("2027-01-02"), now.0), "Sat 2 Jan 2027");
}

fn weekend_data(weekdays: Vec<u8>) -> WeekendOutingData {
    WeekendOutingData {
        student: Some(OutingStudent {
            registration_number: "22BCE0001".into(),
            parent_contact_number: "9000000000".into(),
            ..OutingStudent::default()
        }),
        notice: String::new(),
        records: vec![WeekendOutingRecord {
            serial: "1".into(),
            hostel_block: "MH-4".into(),
            room_number: "211".into(),
            place: "Vijayawada".into(),
            purpose: "Movie".into(),
            time_slot: "9:30 AM- 3:30PM".into(),
            date: "2026-11-08".into(),
            status: "Outing Request Accepted".into(),
            pass_id: "W24859931194".into(),
            cancel_id: String::new(),
        }],
        places: vec![OutingOption {
            value: "Vijayawada".into(),
            label: "Vijayawada".into(),
        }],
        time_slots: vec![OutingOption {
            value: "12:30 PM- 6:30PM".into(),
            label: "12:30 AM- 6:30PM".into(),
        }],
        purpose_max_length: 20,
        max_days_ahead: 6,
        weekdays,
        update_time: 9,
    }
}

#[test]
fn weekend_days_dates_and_requests() {
    // Saturday: VTOP's picker leaves only Monday; Sunday comes back.
    let saturday = day("2026-11-07");
    let outing = WeekendOuting::new(weekend_data(vec![1]), (saturday, 600));
    assert!(outing.open);
    assert_eq!(outing.dates, [day("2026-11-08"), day("2026-11-09")]);
    assert_eq!(outing.days_label, "Sundays and Mondays");
    assert_eq!(outing.facts[0].value, "Sun & Mon");
    assert_eq!(outing.facts[1].value, "Sun 8 Nov");
    assert_eq!(outing.slots[0].label, "12:30 PM – 6:30 PM");
    assert_eq!(outing.parent_contact.as_deref(), Some("9000000000"));
    let request = &outing.requests[0];
    assert_eq!(
        when(&request.when),
        [(None, "Sun 8 Nov · 9:30 AM – 3:30 PM")]
    );
    assert_eq!(request.highlight.as_deref(), Some("TOMORROW"));
    assert_eq!(request.standing, OutingStanding::Approved);

    // Never today; a week with no allowed day closes the form with a reason.
    let sunday = day("2026-11-08");
    assert_eq!(
        weekend_dates(&WeekendOutingRules::from(&weekend_data(vec![0])), sunday),
        [day("2026-11-09")]
    );
    let mut none = weekend_data(vec![]);
    none.max_days_ahead = 0;
    let closed = WeekendOuting::new(none, (sunday, 0));
    assert!(!closed.open);
    assert_eq!(closed.notice, "No weekend outing days are open this week.");
    let mut shut = weekend_data(vec![0, 1]);
    shut.student = None;
    shut.notice = "Applications open on Friday".into();
    let shut = WeekendOuting::new(shut, (sunday, 0));
    assert_eq!(
        (shut.open, shut.notice.as_str()),
        (false, "Applications open on Friday")
    );
}

#[test]
fn weekend_checks() {
    let rules = WeekendOutingRules::from(&weekend_data(vec![0, 1]));
    let friday = day("2026-11-06");
    let ok = weekend_check(
        &rules,
        "Movie",
        Some(day("2026-11-08")),
        "9876543210",
        friday,
    );
    assert_eq!(ok.first(), None);
    let bad = weekend_check(&rules, "  ", Some(day("2026-11-07")), "98765", friday);
    assert_eq!(bad.purpose.as_deref(), Some("Add why you're going"));
    assert_eq!(
        bad.day.as_deref(),
        Some("VTOP doesn't allow weekend outings on this day.")
    );
    assert_eq!(
        bad.contact.as_deref(),
        Some("Enter a 10-digit mobile number.")
    );
    assert_eq!(
        weekend_check(&rules, "x", None, "9876543210", friday)
            .day
            .as_deref(),
        Some("Pick a day")
    );
}

#[test]
fn general_checks_follow_the_flutter_rules() {
    let rules = rules();
    let now = (day("2026-11-06"), 600);
    let m = |offset: i32, minute: i32| OutingMoment {
        day: now.0 + offset,
        minute,
    };
    let check =
        |leaving, returning| general_check(&rules, "Guntur", "Visit", leaving, returning, now);

    // Exactly a day ahead is enough notice.
    let fine = check(m(1, 600), m(1, 18 * 60));
    assert_eq!(fine.first(), None);
    assert_eq!(fine.away.as_deref(), Some("Away for 8 h"));
    assert_eq!(
        check(m(2, 600), m(3, 720)).away.as_deref(),
        Some("Away for 1 d 2 h")
    );
    assert_eq!(
        check(m(1, 590), m(1, 18 * 60)).leaving.as_deref(),
        Some("Needs 24 h notice: leave after Sat 7 Nov, 10:00 AM")
    );
    assert_eq!(
        check(m(2, 22 * 60 + 30), m(3, 600)).leaving.as_deref(),
        Some("Leave between 6:00 AM and 10:00 PM")
    );
    assert_eq!(
        check(m(31, 600), m(31, 700)).leaving.as_deref(),
        Some("You can apply up to 30 days ahead (by 6 Dec).")
    );
    let late = check(m(2, 600), m(2, 21 * 60));
    assert_eq!(
        late.returning.as_deref(),
        Some("Be back between 6:00 AM and 8:00 PM")
    );
    assert_eq!(late.away, None);
    assert_eq!(
        check(m(2, 600), m(2, 540)).returning.as_deref(),
        Some("Return time must be after your leaving time.")
    );
    let texts = general_check(&rules, "   ", &"x".repeat(26), m(2, 600), m(2, 700), now);
    assert_eq!(texts.place.as_deref(), Some("Add where you're going"));
    assert_eq!(texts.purpose.as_deref(), Some("At most 25 characters"));
    assert_eq!(texts.first().as_deref(), Some("Add where you're going"));
    assert_eq!(
        check(m(2, 600), m(18, 600)).returning.as_deref(),
        Some("You can stay up to 15 days (back by 23 Nov).")
    );
    assert_eq!(check(m(2, 600), m(17, 600)).returning, None);
    assert_eq!(general_return_last_day(rules.clone(), now.0), now.0 + 15);
}

#[test]
fn vacations_need_no_notice_and_count_both_ends() {
    let now = (day("2026-11-06"), 600);
    let data = GeneralOutingData {
        max_days_ahead: 0,
        max_days_away: 30,
        ..general_data(vec![general_record(
            ("2026-12-01", "09:00 AM"),
            ("2026-12-20", "06:00 PM"),
            "Waiting",
            "",
            "V1",
        )])
    };
    let outing = GeneralOuting::new(OutingKind::Vacation, data, now);
    assert_eq!(outing.rules.kind, OutingKind::Vacation);
    assert_eq!(outing.requests[0].kind, OutingKind::Vacation);
    assert!(outing.requests[0].key.starts_with("vacation."));
    assert_eq!((outing.first_day, outing.last_day), (now.0, now.0 + 365));
    let facts: Vec<_> = outing
        .facts
        .iter()
        .map(|f| (f.label.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Apply", "From today, no notice"),
            ("Stay", "Up to 30 days"),
            ("Leave", "6 AM – 10 PM"),
            ("Back by", "8 PM")
        ]
    );
    let rules = outing.rules;
    let m = |offset: i32, minute: i32| OutingMoment {
        day: now.0 + offset,
        minute,
    };
    let check =
        |leaving, returning| general_check(&rules, "Home", "Vacation", leaving, returning, now);
    assert_eq!(check(m(0, 660), m(0, 1200)).first(), None);
    assert_eq!(check(m(60, 600), m(60, 1200)).first(), None);
    assert_eq!(
        check(m(0, 540), m(0, 1200)).leaving.as_deref(),
        Some("That time has passed: leave after Fri 6 Nov, 10:00 AM")
    );
    assert_eq!(check(m(1, 600), m(30, 600)).returning, None);
    assert_eq!(
        check(m(1, 600), m(31, 600)).returning.as_deref(),
        Some("You can stay up to 30 days (back by 6 Dec).")
    );
    assert_eq!(general_return_last_day(rules.clone(), now.0), now.0 + 29);
    assert_eq!(earliest_leaving(&rules, (now.0, 600)), m(0, 630));
}

#[test]
fn the_form_starts_just_over_a_day_ahead() {
    let rules = rules();
    let today = day("2026-11-06");
    let at = |day: i32, minute: i32| OutingMoment { day, minute };
    assert_eq!(earliest_leaving(&rules, (today, 600)), at(today + 1, 630));
    // Past the last hour: the next morning; before the first: that morning.
    assert_eq!(
        earliest_leaving(&rules, (today, 23 * 60)),
        at(today + 2, 360)
    );
    assert_eq!(earliest_leaving(&rules, (today, 120)), at(today + 1, 360));
    assert_eq!(
        default_return(&rules, at(today + 1, 630)),
        at(today + 1, 1200)
    );
    assert_eq!(
        default_return(&rules, at(today + 1, 1260)),
        at(today + 2, 1200)
    );
    let any = GeneralOutingRules {
        out_hours: vec![],
        in_hours: vec![],
        ..rules
    };
    assert_eq!(
        earliest_leaving(&any, (today, 23 * 60)),
        at(today + 1, 23 * 60 + 30)
    );
    assert!(offered(&[], 3));
}

#[test]
fn slots_clocks_and_dates() {
    assert_eq!(time_slot("9:30 AM- 3:30PM"), Some((570, 930)));
    assert_eq!(time_slot("12:30 PM- 6:30PM"), Some((750, 1110)));
    assert_eq!(time_slot("7 AM - 1PM"), Some((420, 780)));
    assert_eq!(slot_label("7 AM - 1PM"), "7:00 AM – 1:00 PM");
    assert_eq!(time_slot("Morning"), None);
    assert_eq!(slot_label("Morning"), "Morning");
    assert_eq!(short_clock(18 * 60), "6 PM");
    assert_eq!(short_clock(390), "6:30 AM");
    assert_eq!(clock(0), "12:00 AM");
    assert_eq!(list_days(&[0], "and", false), "Sundays");
    assert_eq!(list_days(&[0, 1, 6], "&", true), "Sun, Mon & Sat");
    assert_eq!(
        outing_date(day("2026-10-11")).unwrap().as_str(),
        "11-Oct-2026"
    );
    assert_eq!(
        outing_date(day("2026-03-05")).unwrap().as_str(),
        "05-Mar-2026"
    );
    assert!(outing_time(24 * 60).is_err());
    assert_eq!(outing_time(9 * 60 + 5).unwrap().minute_field(), "05");
    assert_eq!(trip_length(0), "");
}
