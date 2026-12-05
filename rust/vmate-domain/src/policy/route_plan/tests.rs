use super::*;

const NOW: i64 = 1_000_000;

/// (chosen, results so far as (route, outcome, at), asked about, at, active)
type ActiveCase<'a> = (Route, &'a [(Route, Outcome, i64)], Route, i64, bool);

fn plan(chosen: Route) -> RoutePlan {
    let mut plan = RoutePlan::new();
    plan.choose(chosen);
    plan
}

fn failed(reason: &str) -> Outcome {
    Outcome::Failed(reason.into())
}

#[test]
fn active_routes() {
    use Route::*;
    let cases: &[ActiveCase<'_>] = &[
        (Direct, &[], Direct, NOW, true),
        (Direct, &[], Proxy, NOW, false),
        (Proxy, &[], Proxy, NOW, true),
        (Proxy, &[], Direct, NOW, false),
        (Proxy, &[(Proxy, failed("x"), NOW)], Proxy, NOW, false),
        (
            Proxy,
            &[(Proxy, failed("x"), NOW)],
            Proxy,
            NOW + SKIP_S - 1,
            false,
        ),
        (
            Proxy,
            &[(Proxy, failed("x"), NOW)],
            Proxy,
            NOW + SKIP_S,
            true,
        ),
        (
            Proxy,
            &[(Proxy, failed("x"), NOW), (Proxy, Outcome::Used, NOW)],
            Proxy,
            NOW,
            true,
        ),
    ];
    for (chosen, results, route, at, want) in cases {
        let mut plan = plan(*chosen);
        for (route, outcome, at) in *results {
            plan.on_result(*route, outcome.clone(), *at);
        }
        assert_eq!(
            plan.active(*route, *at),
            *want,
            "{chosen:?} {results:?} {route:?} at {at}"
        );
    }
}

#[test]
fn status_lists_live_skips_and_the_last_use() {
    let mut plan = plan(Route::Proxy);
    plan.on_result(Route::Proxy, failed("502"), NOW);
    plan.on_result(Route::Direct, Outcome::Used, NOW + 20);
    let status = plan.status(NOW + 30);
    assert_eq!(status.chosen, Route::Proxy);
    assert_eq!(
        status.last_use,
        Some(LastRouteUse {
            route: Route::Direct,
            at: NOW + 20
        })
    );
    let skips: Vec<_> = status
        .skipped
        .iter()
        .map(|skip| (skip.route, skip.until, skip.reason.as_str()))
        .collect();
    assert_eq!(skips, [(Route::Proxy, NOW + SKIP_S, "502")]);
    assert_eq!(status.retry_in_secs, Some(SKIP_S - 30));
    assert!(plan.status(NOW + SKIP_S).skipped.is_empty());
}

#[test]
fn choose_and_forget_clear_skips() {
    let mut plan = plan(Route::Proxy);
    plan.on_result(Route::Proxy, failed("x"), NOW);
    plan.on_result(Route::Proxy, Outcome::Used, NOW);
    plan.on_result(Route::Proxy, failed("x"), NOW);
    plan.choose(Route::Proxy);
    assert!(plan.active(Route::Proxy, NOW));
    assert_eq!(
        plan.status(NOW).last_use.map(|last| last.route),
        Some(Route::Proxy)
    );
    plan.forget();
    assert_eq!(plan, RoutePlan::new());
}

#[test]
fn stored_route_roundtrips_and_falls_back_legacy_routes_to_direct() {
    for (route, wire) in [(Route::Direct, "\"direct\""), (Route::Proxy, "\"proxy\"")] {
        let stored = StoredRoute::from(route);
        assert_eq!(serde_json::to_string(&stored).unwrap(), wire);
        let parsed: StoredRoute = serde_json::from_str(wire).unwrap();
        assert_eq!(Route::from(parsed), route);
    }
    for legacy in ["\"server\"", "\"udp\"", "\"unknown_future\""] {
        let parsed: StoredRoute = serde_json::from_str(legacy).unwrap();
        assert_eq!(Route::from(parsed), Route::Direct, "{legacy}");
    }
}

#[test]
fn retry_in_secs_stays_bounded_at_extreme_timestamps() {
    let mut plan = plan(Route::Proxy);
    plan.on_result(Route::Proxy, failed("502"), i64::MAX);
    let status = plan.status(i64::MAX);
    assert_eq!(status.retry_in_secs, Some(SKIP_S));
    assert!(
        (1..=SKIP_S).contains(&status.retry_in_secs.unwrap()),
        "retry_in_secs at i64::MAX must stay in 1..=SKIP_S"
    );

    plan.on_result(Route::Proxy, failed("502"), i64::MAX - 10);
    let near_max = plan.status(i64::MAX);
    assert_eq!(near_max.retry_in_secs, Some(SKIP_S - 10));

    plan.on_result(Route::Proxy, failed("502"), i64::MIN);
    assert_eq!(plan.status(i64::MIN).retry_in_secs, Some(SKIP_S));
    assert_eq!(plan.status(i64::MIN + SKIP_S - 1).retry_in_secs, Some(1));
    assert_eq!(plan.status(i64::MIN + SKIP_S).retry_in_secs, None);
    assert_eq!(plan.status(i64::MAX).retry_in_secs, None);
}
