use super::*;
use crate::policy::settings_rows::SettingChange;

fn switch_of(rows: &[SettingRow], want: SwitchKey) -> (bool, bool) {
    rows.iter()
        .find_map(|row| match row {
            SettingRow::Switch {
                key, on, enabled, ..
            } if *key == want => Some((*on, *enabled)),
            _ => None,
        })
        .unwrap()
}

/// The hub's page rows: (page, detail, warning).
fn hub(s: &Settings, host: &SettingsHost) -> Vec<(SettingsPage, String, bool)> {
    settings_rows(SettingsPage::Main, s.clone(), host.clone())
        .into_iter()
        .filter_map(|row| match row {
            SettingRow::Page { item, page } => {
                Some((page, item.detail, item.tone == Some(RowTone::Warning)))
            }
            _ => None,
        })
        .collect()
}

fn phone() -> SettingsHost {
    SettingsHost {
        live_updates: true,
        class_mode: true,
        assistant: true,
        otp_ready: true,
        dnd_access: true,
        live_promoted: true,
        semester: Some("Fall 2026-27".into()),
        connected_apps: true,
        proxy: true,
        ..SettingsHost::default()
    }
}

/// What a row leads to, so a test can check every option is still somewhere.
#[derive(Debug, PartialEq)]
enum Reach {
    Switch(SwitchKey),
    Custom(CustomRow),
    Link(String),
}

#[test]
fn every_option_is_on_one_hub_page() {
    let host = phone();
    let s = Settings {
        calculated_insights: true,
        live_updates: true,
        class_mode: true,
        developer_enabled: true,
        ..Settings::default()
    };
    let pages: Vec<_> = hub(&s, &host).into_iter().map(|(page, ..)| page).collect();
    assert_eq!(pages, GROUPS.map(|(page, ..)| page));
    let reach: Vec<(SettingsPage, Reach)> = std::iter::once(SettingsPage::Main)
        .chain(pages.iter().copied())
        .flat_map(|page| {
            settings_rows(page, s.clone(), host.clone())
                .into_iter()
                .filter_map(move |row| match row {
                    SettingRow::Switch { key, .. } => Some((page, Reach::Switch(key))),
                    SettingRow::Custom { id } | SettingRow::Block { id } => {
                        Some((page, Reach::Custom(id)))
                    }
                    SettingRow::Link { to, .. } => Some((page, Reach::Link(to))),
                    _ => None,
                })
        })
        .collect();
    use SettingsPage as P;
    let want = [
        (P::Main, Reach::Link("account".into())),
        (P::Main, Reach::Custom(CustomRow::Semester)),
        (P::Main, Reach::Switch(SwitchKey::SemesterPicker)),
        (P::Main, Reach::Custom(CustomRow::OtpAutofill)),
        (P::Main, Reach::Custom(CustomRow::Feedback)),
        (P::Main, Reach::Custom(CustomRow::About)),
        (P::Main, Reach::Custom(CustomRow::SignOut)),
        (P::Notifications, Reach::Custom(CustomRow::BackgroundSync)),
        (P::Notifications, Reach::Switch(SwitchKey::AutoRefresh)),
        (P::Notifications, Reach::Link("sync_history".into())),
        (P::Notifications, Reach::Switch(SwitchKey::LiveUpdates)),
        (P::Notifications, Reach::Custom(CustomRow::AllowLiveUpdates)),
        (P::Notifications, Reach::Custom(CustomRow::LiveUpdateKinds)),
        (P::Notifications, Reach::Custom(CustomRow::ClassMode)),
        (P::Appearance, Reach::Custom(CustomRow::Appearance)),
        (P::Insights, Reach::Switch(SwitchKey::CalculatedInsights)),
        (P::Insights, Reach::Switch(SwitchKey::ShowSkipAdvice)),
        (P::Insights, Reach::Custom(CustomRow::AttendanceGuide)),
        (P::CalendarApps, Reach::Custom(CustomRow::Calendar)),
        (P::CalendarApps, Reach::Custom(CustomRow::Assistant)),
        (P::CalendarApps, Reach::Link("connected_apps".into())),
        (P::MessDownloads, Reach::Custom(CustomRow::MessTimings)),
        (P::MessDownloads, Reach::Custom(CustomRow::DownloadFolder)),
        (P::Advanced, Reach::Custom(CustomRow::Connection)),
        (P::Advanced, Reach::Custom(CustomRow::Server)),
        (P::Advanced, Reach::Link("activity.history".into())),
        (P::Advanced, Reach::Link("developer".into())),
    ];
    for (page, what) in want {
        assert!(
            reach.iter().any(|(p, r)| *p == page && *r == what),
            "{what:?} not on {page:?}"
        );
    }
    // Sign out is only on the main Settings page.
    assert_eq!(
        reach
            .iter()
            .filter(|(_, r)| *r == Reach::Custom(CustomRow::SignOut))
            .count(),
        1
    );

    let demo = SettingsHost {
        demo: true,
        ..SettingsHost::default()
    };
    for page in std::iter::once(SettingsPage::Main).chain(GROUPS.map(|(page, ..)| page)) {
        let rows = settings_rows(page, Settings::default(), demo.clone());
        for gone in [
            CustomRow::OtpAutofill,
            CustomRow::Connection,
            CustomRow::Server,
            CustomRow::Feedback,
        ] {
            assert!(!rows.contains(&SettingRow::Custom { id: gone }));
        }
    }
}

#[test]
fn feedback_sits_under_advanced_only_when_it_can_reach_the_server() {
    let feedback = SettingRow::Custom {
        id: CustomRow::Feedback,
    };
    let rows = settings_rows(SettingsPage::Main, Settings::default(), phone());
    let at = rows.iter().position(|row| *row == feedback).unwrap();
    assert!(matches!(
        rows[at - 1],
        SettingRow::Page {
            page: SettingsPage::Advanced,
            ..
        }
    ));
    let without = [
        SettingsHost {
            demo: true,
            ..phone()
        },
        SettingsHost {
            connected_apps: false,
            ..phone()
        },
    ];
    for host in without {
        let rows = settings_rows(SettingsPage::Main, Settings::default(), host);
        assert!(!rows.contains(&feedback));
    }
}

#[test]
fn hub_rows_sum_up_their_page_and_show_its_warning() {
    let paused = Settings {
        background_sync: true,
        sync_health: SyncHealth::Paused {
            reason: crate::policy::sync_health::PauseReason::NoCode,
        },
        ..Settings::default()
    };
    let dark = Settings {
        theme_mode: ThemeMode::Dark,
        pure_black: true,
        ..Settings::default()
    };
    let custom = Settings {
        calendar_sync: true,
        calculated_insights: true,
        show_skip_advice: true,
        mess_timings: Some(Vec::new()),
        background_sync: true,
        sync_hours: 6,
        live_updates: true,
        ..Settings::default()
    };
    let rejected = SettingsHost {
        rejected: true,
        ..phone()
    };
    let no_dnd = SettingsHost {
        dnd_access: false,
        ..phone()
    };
    let class = Settings {
        class_mode: true,
        ..Settings::default()
    };
    use SettingsPage as P;
    let rejected_main = settings_rows(P::Main, Settings::default(), rejected);
    assert!(rejected_main.iter().any(|row| matches!(
        row,
        SettingRow::Link { item, to }
            if to == "account"
                && item.tone == Some(RowTone::Warning)
                && item.detail == "VTOP rejected the saved password"
    )));
    let cases = [
        (
            P::Notifications,
            Settings::default(),
            phone(),
            "Not checking for changes",
            false,
        ),
        (
            P::Notifications,
            custom.clone(),
            phone(),
            "Every 6 h · Live updates on",
            false,
        ),
        (
            P::Notifications,
            paused,
            phone(),
            "Paused: No code came in time",
            true,
        ),
        (
            P::Notifications,
            class,
            no_dnd,
            "Allow Do Not Disturb access",
            true,
        ),
        (P::Appearance, dark, phone(), "Dark · Pure black", false),
        (P::Insights, Settings::default(), phone(), "Off", false),
        (
            P::Insights,
            custom.clone(),
            phone(),
            "On · Classes you can skip",
            false,
        ),
        (
            P::CalendarApps,
            custom.clone(),
            phone(),
            "Calendar on · Connected apps",
            false,
        ),
        (
            P::MessDownloads,
            Settings::default(),
            phone(),
            "VIT-AP timings · Downloads",
            false,
        ),
        (
            P::MessDownloads,
            custom,
            phone(),
            "Your mess timings · Downloads",
            false,
        ),
        (
            P::Advanced,
            Settings::default(),
            phone(),
            "How the app reaches VTOP · Server · Activity",
            false,
        ),
    ];
    for (page, s, host, detail, warn) in cases {
        let got = hub(&s, &host)
            .into_iter()
            .find(|(p, ..)| *p == page)
            .unwrap();
        assert_eq!((got.1.as_str(), got.2), (detail, warn), "{page:?}");
    }
}

#[test]
fn skip_advice_needs_insights_and_a_switch_saves() {
    let mut s = Settings {
        show_skip_advice: true,
        ..Settings::default()
    };
    let rows = settings_rows(SettingsPage::Insights, s.clone(), SettingsHost::default());
    assert_eq!(switch_of(&rows, SwitchKey::ShowSkipAdvice), (false, false));
    s.apply(SettingChange::Switch {
        key: SwitchKey::CalculatedInsights,
        value: true,
    });
    let rows = settings_rows(SettingsPage::Insights, s, SettingsHost::default());
    assert_eq!(switch_of(&rows, SwitchKey::ShowSkipAdvice), (true, true));
}

#[test]
fn a_changed_tunable_shows_its_default_and_counts() {
    let mut s = Settings::default();
    s.apply(SettingChange::Tunable {
        key: TunableKey::SlowPage,
        value: Some(TunableKey::SlowPage.spec().default + 1),
    });
    let rows = settings_rows(SettingsPage::Developer, s, SettingsHost::default());
    assert!(rows.iter().any(|row| matches!(
        row,
        SettingRow::Section { title: Some(title), note: Some(note), .. } if title == "Refresh times" && note == "1 changed"
    )));
    let defaults: Vec<_> = rows
        .iter()
        .filter_map(|row| match row {
            SettingRow::Number {
                default_shown: Some(shown),
                ..
            } => Some(shown.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(defaults.len(), 1);
}

#[test]
fn vitian_backup_row_sits_above_notifications_only_when_available() {
    let s = Settings::default();
    let hidden = settings_rows(SettingsPage::Main, s.clone(), phone());
    assert!(!hidden.iter().any(|row| matches!(
        row,
        SettingRow::Custom {
            id: CustomRow::VitianBackup
        }
    )));

    let shown = settings_rows(
        SettingsPage::Main,
        s.clone(),
        SettingsHost {
            vitian_available: true,
            ..phone()
        },
    );
    let vitian_pos = shown
        .iter()
        .position(|row| {
            matches!(
                row,
                SettingRow::Custom {
                    id: CustomRow::VitianBackup
                }
            )
        })
        .expect("vitian backup row present");
    let notif_pos = shown
        .iter()
        .position(|row| {
            matches!(
                row,
                SettingRow::Page {
                    page: SettingsPage::Notifications,
                    ..
                }
            )
        })
        .expect("notifications row present");
    assert!(vitian_pos < notif_pos);

    let demo = settings_rows(
        SettingsPage::Main,
        s,
        SettingsHost {
            demo: true,
            vitian_available: true,
            ..phone()
        },
    );
    assert!(!demo.iter().any(|row| matches!(
        row,
        SettingRow::Custom {
            id: CustomRow::VitianBackup
        }
    )));
}

#[test]
fn feature_flags_hide_connected_apps_and_connection_while_keeping_server_row() {
    let off = SettingsHost {
        connected_apps: false,
        proxy: false,
        ..phone()
    };
    let cal_rows = settings_rows(SettingsPage::CalendarApps, Settings::default(), off.clone());
    assert!(!cal_rows.iter().any(|row| matches!(
        row,
        SettingRow::Link { to, .. } if to == "connected_apps"
    )));
    let adv_rows = settings_rows(SettingsPage::Advanced, Settings::default(), off.clone());
    assert!(!adv_rows.contains(&SettingRow::Custom {
        id: CustomRow::Connection,
    }));
    assert!(adv_rows.contains(&SettingRow::Custom {
        id: CustomRow::Server,
    }));

    let adv_summary = hub(&Settings::default(), &off)
        .into_iter()
        .find(|(p, ..)| *p == SettingsPage::Advanced)
        .unwrap();
    assert_eq!(adv_summary.1, "Server · Activity");
}

#[test]
fn live_update_cards_follow_the_switch_and_the_hub_names_what_is_on() {
    let host = phone();
    let rows = |s: &Settings, page| settings_rows(page, s.clone(), host.clone());
    let off = Settings::default();
    let on = Settings {
        live_updates: true,
        ..Settings::default()
    };
    // Onboarding and Notifications both carry the switch, then the cards, then Allow.
    for page in [SettingsPage::LiveUpdates, SettingsPage::Notifications] {
        let shown = rows(&on, page);
        let at = |want: &SettingRow| shown.iter().position(|r| r == want);
        let switch = shown
            .iter()
            .position(|r| {
                matches!(
                    r,
                    SettingRow::Switch {
                        key: SwitchKey::LiveUpdates,
                        ..
                    }
                )
            })
            .unwrap();
        let cards = at(&SettingRow::Custom {
            id: CustomRow::LiveUpdateKinds,
        })
        .unwrap();
        let allow = at(&SettingRow::Custom {
            id: CustomRow::AllowLiveUpdates,
        })
        .unwrap();
        assert!(switch + 1 == cards && cards < allow, "{page:?}");
        // While off, the cards' row stays (drawing nothing) so they can fold away.
        let hidden = rows(&off, page);
        assert!(hidden.contains(&SettingRow::Custom {
            id: CustomRow::LiveUpdateKinds
        }));
        assert!(!hidden.contains(&SettingRow::Custom {
            id: CustomRow::AllowLiveUpdates
        }));
    }
    // Without Live updates on the phone, none of it.
    let old_phone = SettingsHost {
        live_updates: false,
        ..phone()
    };
    assert!(settings_rows(SettingsPage::LiveUpdates, on.clone(), old_phone).is_empty());

    let notifications = |s: &Settings| {
        hub(s, &host)
            .into_iter()
            .find(|(p, ..)| *p == SettingsPage::Notifications)
            .unwrap()
            .1
    };
    let mut s = on.clone();
    assert!(notifications(&s).contains("Live updates on"));
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Outings,
        on: false,
    });
    assert!(notifications(&s).contains("Live classes, exams"));
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Timetable,
        on: false,
    });
    assert!(notifications(&s).contains("Live exams"));
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Exams,
        on: false,
    });
    assert!(notifications(&s).contains("Live updates paused"));
    assert!(!notifications(&off).contains("Live"));
}

#[test]
fn developer_community_draft_row_follows_preview_update() {
    let rows = settings_rows(
        SettingsPage::Developer,
        Settings::default(),
        SettingsHost::default(),
    );
    let idx = rows
        .iter()
        .position(
            |r| matches!(r, SettingRow::Action { item, .. } if item.tag == "dev.update_preview"),
        )
        .expect("dev.update_preview present");
    match &rows[idx + 1] {
        SettingRow::Action { item, action, .. } => {
            assert_eq!(item.tag, "dev.community_draft");
            assert_eq!(item.label, "Community draft");
            assert_eq!(item.detail, "See the page before students do");
            assert_eq!(*action, SettingAction::PreviewCommunity);
        }
        other => panic!("expected community draft action row, got {other:?}"),
    }
}
