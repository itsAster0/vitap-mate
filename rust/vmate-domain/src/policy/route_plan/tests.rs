use super::*;

const NOW: i64 = 1_000_000;

/// (chosen, results so far as (route, outcome, at), asked about, at, active)
type ActiveCase<'a> = (Route, &'a [(Route, Outcome, i64)], Route, i64, bool);
/// (name, otp pending, consented, the edge's answers, the steps)
type StepCase = (
    &'static str,
    bool,
    bool,
    Vec<Result<(), ServerError>>,
    Vec<Next>,
);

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
        (Direct, &[], Server, NOW, false),
        (Proxy, &[], Proxy, NOW, true),
        (Proxy, &[], Server, NOW, false),
        (Proxy, &[(Proxy, failed("x"), NOW)], Proxy, NOW, false),
        (Server, &[], Server, NOW, true),
        (Server, &[], Udp, NOW, false),
        (Udp, &[], Udp, NOW, true),
        (Udp, &[], Server, NOW, true),
        (Udp, &[], Direct, NOW, false),
        (Server, &[(Server, failed("x"), NOW)], Server, NOW, false),
        (
            Server,
            &[(Server, failed("x"), NOW)],
            Server,
            NOW + SKIP_S - 1,
            false,
        ),
        (
            Server,
            &[(Server, failed("x"), NOW)],
            Server,
            NOW + SKIP_S,
            true,
        ),
        (
            Server,
            &[(Server, failed("x"), NOW), (Server, Outcome::Used, NOW)],
            Server,
            NOW,
            true,
        ),
        (Udp, &[(Udp, failed("x"), NOW)], Udp, NOW, false),
        (Udp, &[(Udp, failed("x"), NOW)], Server, NOW, true),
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
fn udp_falls_back_to_server_then_direct() {
    // (chosen, failed routes at NOW, at, next)
    let cases: &[(Route, &[Route], i64, Option<Route>)] = &[
        (Route::Direct, &[], NOW, None),
        (Route::Proxy, &[], NOW, None),
        (Route::Server, &[], NOW, Some(Route::Server)),
        (Route::Udp, &[], NOW, Some(Route::Udp)),
        (Route::Udp, &[Route::Udp], NOW, Some(Route::Server)),
        (Route::Udp, &[Route::Udp, Route::Server], NOW, None),
        (Route::Udp, &[Route::Udp], NOW + SKIP_S, Some(Route::Udp)),
        (Route::Server, &[Route::Server], NOW, None),
    ];
    for (chosen, fails, at, want) in cases {
        let mut plan = plan(*chosen);
        for route in *fails {
            plan.on_result(*route, failed("down"), NOW);
        }
        assert_eq!(plan.next(*at), *want, "{chosen:?} {fails:?} at {at}");
    }
}

#[test]
fn status_lists_live_skips_and_the_last_use() {
    let mut plan = plan(Route::Udp);
    plan.on_result(Route::Server, failed("late"), NOW + 10);
    plan.on_result(Route::Udp, failed("lossy"), NOW);
    plan.on_result(Route::Direct, Outcome::Used, NOW + 20);
    let status = plan.status(NOW + 30);
    assert_eq!(status.chosen, Route::Udp);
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
    assert_eq!(
        skips,
        [
            (Route::Udp, NOW + SKIP_S, "lossy"),
            (Route::Server, NOW + 10 + SKIP_S, "late"),
        ]
    );
    assert!(plan.status(NOW + 10 + SKIP_S).skipped.is_empty());
}

#[test]
fn choose_and_forget_clear_skips() {
    let mut plan = plan(Route::Server);
    plan.on_result(Route::Server, failed("x"), NOW);
    plan.on_result(Route::Server, Outcome::Used, NOW);
    plan.on_result(Route::Server, failed("x"), NOW);
    plan.choose(Route::Server);
    assert!(plan.active(Route::Server, NOW));
    assert_eq!(
        plan.status(NOW).last_use.map(|last| last.route),
        Some(Route::Server)
    );
    plan.forget();
    assert_eq!(plan, RoutePlan::new());
}

/// The steps a server page takes, given the student's answer and the edge's answers in turn
/// (`Ok` a page; the relogin's answers come after the fetch that expired).
fn steps(otp: bool, yes: bool, answers: &[Result<(), ServerError>]) -> Vec<Next> {
    let mut fetch = ServerFetch::default();
    let mut answers = answers.iter().cloned();
    let mut next = ServerFetch::start(otp, true);
    let mut steps = vec![next.clone()];
    loop {
        next = match next {
            Next::Ask => fetch.consented(yes),
            Next::Fetch => match answers.next().unwrap() {
                Ok(()) => return steps,
                Err(error) => fetch.fetched(error),
            },
            Next::Relogin => fetch.relogged(answers.next().unwrap()),
            Next::Fail(_) | Next::GiveUp => return steps,
        };
        steps.push(next.clone());
    }
}

#[test]
fn server_page_waits_for_the_regno() {
    assert_eq!(ServerFetch::start(false, true), Next::Ask);
    assert_eq!(ServerFetch::start(false, false), Next::GiveUp);
    assert_eq!(ServerFetch::start(true, true), Next::GiveUp);
}

#[test]
fn a_server_without_the_function_is_skipped() {
    let mut fetch = ServerFetch::default();
    assert_eq!(
        fetch.fetched(ServerError::NotFound),
        Next::Fail("the server has no such function".into())
    );
    assert_eq!(
        fetch.relogged(Err(ServerError::NotFound)),
        Next::Fail("the server has no such function".into())
    );
}

#[test]
fn server_page_steps() {
    use Next::*;
    use ServerError::{Expired, Failed};
    let down = || Failed("server unreachable".into());
    let fail = || Fail("server unreachable".into());
    let cases: Vec<StepCase> = vec![
        ("otp pending", true, true, vec![], vec![GiveUp]),
        (
            "denied: Direct, no skip",
            false,
            false,
            vec![],
            vec![Ask, GiveUp],
        ),
        ("page", false, true, vec![Ok(())], vec![Ask, Fetch]),
        (
            "server failed",
            false,
            true,
            vec![Err(down())],
            vec![Ask, Fetch, fail()],
        ),
        (
            "expired once, then retried",
            false,
            true,
            vec![Err(Expired), Ok(()), Ok(())],
            vec![Ask, Fetch, Relogin, Fetch],
        ),
        (
            "expired twice",
            false,
            true,
            vec![Err(Expired), Ok(()), Err(Expired)],
            vec![Ask, Fetch, Relogin, Fetch, GiveUp],
        ),
        (
            "relogin failed",
            false,
            true,
            vec![Err(Expired), Err(down())],
            vec![Ask, Fetch, Relogin, fail()],
        ),
        (
            "relogin needs the phone",
            false,
            true,
            vec![Err(Expired), Err(Expired)],
            vec![Ask, Fetch, Relogin, GiveUp],
        ),
        (
            "retry failed",
            false,
            true,
            vec![Err(Expired), Ok(()), Err(down())],
            vec![Ask, Fetch, Relogin, Fetch, fail()],
        ),
    ];
    for (name, otp, yes, answers, want) in cases {
        assert_eq!(steps(otp, yes, &answers), want, "{name}");
    }
}

#[test]
fn stored_route_roundtrips_snake_case() {
    for (route, wire) in [
        (Route::Direct, "\"direct\""),
        (Route::Proxy, "\"proxy\""),
        (Route::Server, "\"server\""),
        (Route::Udp, "\"udp\""),
    ] {
        let stored = StoredRoute::from(route);
        assert_eq!(serde_json::to_string(&stored).unwrap(), wire);
        let parsed: StoredRoute = serde_json::from_str(wire).unwrap();
        assert_eq!(Route::from(parsed), route);
    }
}
