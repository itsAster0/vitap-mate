//! The floating nav bar's tabs (feature ids) as the student edits them: the rules
//! [`normalize_nav_tabs`] enforces (at most five, always "more") hold after every edit.

pub use crate::policy::settings_rows::{NAV_TABS_MAX, NAV_TABS_MORE, normalize_nav_tabs};

/// The most tabs the bar holds, "more" included.
pub fn nav_tabs_max() -> u32 {
    NAV_TABS_MAX as u32
}

/// `ids` cleaned: trimmed, deduped, blanks dropped, "more" kept (added last if missing), at most five.
pub fn nav_tabs_normalize(ids: Vec<String>) -> Vec<String> {
    normalize_nav_tabs(ids)
}

/// Pins `id` before "more" when "more" is last; unchanged when already pinned or full.
pub fn nav_tabs_add(tabs: Vec<String>, id: String) -> Vec<String> {
    if tabs.contains(&id) || tabs.len() >= NAV_TABS_MAX {
        return tabs;
    }
    let at = match tabs.iter().position(|tab| tab == NAV_TABS_MORE) {
        Some(more) if more + 1 == tabs.len() => more,
        _ => tabs.len(),
    };
    let mut next = tabs;
    next.insert(at, id);
    normalize_nav_tabs(next)
}

/// Unpins `id`; "more" can't be removed.
pub fn nav_tabs_remove(tabs: Vec<String>, id: String) -> Vec<String> {
    if id == NAV_TABS_MORE {
        return tabs;
    }
    tabs.into_iter().filter(|tab| *tab != id).collect()
}

/// Moves `id` to index `to` (clamped).
pub fn nav_tabs_move(tabs: Vec<String>, id: String, to: i32) -> Vec<String> {
    if !tabs.contains(&id) {
        return tabs;
    }
    let mut rest: Vec<String> = tabs.into_iter().filter(|tab| *tab != id).collect();
    let at = usize::try_from(to).unwrap_or(0).min(rest.len());
    rest.insert(at, id);
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    #[test]
    fn add_goes_before_more_and_stops_at_five() {
        let five = nav_tabs_add(
            nav_tabs_add(tabs(&["timetable", "attendance", "more"]), "marks".into()),
            "exams".into(),
        );
        assert_eq!(
            five,
            tabs(&["timetable", "attendance", "marks", "exams", "more"])
        );
        assert_eq!(nav_tabs_add(five.clone(), "grades".into()), five);
        assert_eq!(
            nav_tabs_add(tabs(&["more", "a"]), "b".into()),
            tabs(&["more", "a", "b"])
        );
    }

    #[test]
    fn remove_keeps_more_and_move_clamps() {
        let default = tabs(&["timetable", "attendance", "more"]);
        assert_eq!(nav_tabs_remove(default.clone(), "more".into()), default);
        assert_eq!(
            nav_tabs_remove(default.clone(), "timetable".into()),
            tabs(&["attendance", "more"])
        );
        assert_eq!(
            nav_tabs_move(default.clone(), "timetable".into(), 99),
            tabs(&["attendance", "more", "timetable"])
        );
        assert_eq!(
            nav_tabs_move(default.clone(), "more".into(), -3),
            tabs(&["more", "timetable", "attendance"])
        );
        assert_eq!(nav_tabs_move(default.clone(), "nope".into(), 0), default);
    }
}
