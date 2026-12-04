use super::*;
use vmate_domain::pages::records::Semester;

fn offline() -> Problem {
    Problem::of(&CoreError::Offline, "f1", false)
}

fn list() -> Semesters {
    Semesters {
        items: vec![Semester::new("AP1".into(), "Fall 2026".into())],
        selected: Some("AP1".into()),
        updated_at: 10,
    }
}

fn newer() -> Semesters {
    Semesters {
        updated_at: 20,
        ..list()
    }
}

fn ready(semesters: Semesters, activity: PageActivity) -> SemesterState {
    SemesterState::Ready {
        semesters,
        activity,
    }
}

fn after(state: SemesterState, events: Vec<SemesterEvent>) -> SemesterState {
    events.into_iter().fold(state, next)
}

use SemesterEvent as E;
use SemesterState as S;
use vmate_domain::contract::SemesterState;

#[test]
fn first_fetch_loads_then_settles() {
    assert_eq!(S::Loading, next(S::None, E::RefreshStarted));
    assert_eq!(
        ready(list(), PageActivity::Idle),
        after(
            S::None,
            vec![E::RefreshStarted, E::RefreshSucceeded(list())]
        )
    );
    assert_eq!(
        S::Failed { problem: offline() },
        after(
            S::None,
            vec![E::RefreshStarted, E::RefreshFailed(offline())]
        )
    );
    assert_eq!(
        S::None,
        after(S::None, vec![E::RefreshStarted, E::RefreshCancelled])
    );
}

#[test]
fn a_cached_list_stays_through_a_failed_refresh() {
    let ready_now = next(S::None, E::CacheRead(Some(list())));
    assert_eq!(ready(list(), PageActivity::Idle), ready_now);
    assert_eq!(
        ready(list(), REFRESHING),
        next(ready_now.clone(), E::RefreshStarted)
    );
    let stale = after(
        ready_now,
        vec![E::RefreshStarted, E::RefreshFailed(offline())],
    );
    assert_eq!(
        ready(list(), PageActivity::Stale { problem: offline() }),
        stale
    );
    assert_eq!(
        ready(newer(), PageActivity::Stale { problem: offline() }),
        next(stale.clone(), E::CacheRead(Some(newer())))
    );
    assert_eq!(
        ready(newer(), PageActivity::Idle),
        after(stale, vec![E::RefreshStarted, E::RefreshSucceeded(newer())])
    );
}

#[test]
fn a_cache_read_mid_refresh_keeps_its_activity() {
    assert_eq!(
        ready(list(), REFRESHING),
        next(S::Loading, E::CacheRead(Some(list())))
    );
    assert_eq!(
        ready(list(), PageActivity::Stale { problem: offline() }),
        next(S::Failed { problem: offline() }, E::CacheRead(Some(list())))
    );
}

#[test]
fn the_list_going_resets() {
    assert_eq!(
        S::None,
        next(ready(list(), PageActivity::Idle), E::CacheRead(None))
    );
    assert_eq!(
        S::Loading,
        next(ready(list(), REFRESHING), E::CacheRead(None))
    );
    assert_eq!(
        S::Failed { problem: offline() },
        next(S::Failed { problem: offline() }, E::CacheRead(None))
    );
}
