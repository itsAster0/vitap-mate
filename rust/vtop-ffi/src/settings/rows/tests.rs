use super::*;
use crate::settings::SettingChange;

fn titles(rows: &[SettingRow]) -> Vec<&str> {
    rows.iter()
        .filter_map(|row| match row {
            SettingRow::Section { title, .. } => Some(title.as_str()),
            SettingRow::Block { title, .. } => title.as_deref(),
            _ => None,
        })
        .collect()
}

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

#[test]
fn main_page_groups_follow_the_phone_and_account() {
    let phone = SettingsHost {
        live_updates: true,
        class_mode: true,
        assistant: true,
        ..SettingsHost::default()
    };
    let rows = settings_rows(SettingsPage::Main, Settings::default(), phone);
    assert_eq!(
        titles(&rows),
        [
            "Account",
            "Sync",
            "Connections",
            "Insights",
            "Live updates",
            "In class",
            "Assistant",
            "Calendar",
            "Appearance",
            "Files and mess",
            "Diagnostics"
        ]
    );
    let demo = SettingsHost {
        demo: true,
        ..SettingsHost::default()
    };
    let rows = settings_rows(SettingsPage::Main, Settings::default(), demo);
    assert!(!titles(&rows).contains(&"Connections"));
    assert!(!rows.contains(&SettingRow::Custom {
        id: CustomRow::OtpAutofill
    }));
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
        SettingRow::Section { title, note: Some(note), .. } if title == "Refresh times" && note == "1 changed"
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
