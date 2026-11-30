use std::fs;

use serde_json::json;

use std::sync::{Arc, Mutex};

use super::super::tests::core_on;
use super::*;
use crate::remote::consent;
use crate::test_edge::Edge;
use crate::{PAGES, SELECTED};

const FETCH_BATCH: &str = "vtop:fetchBatch";
const ATTENDANCE: &str =
    include_str!("../../../../../vtop-proto/tests/fixtures/attendance.expected.json");

/// A core on `route` with semester AP1 picked.
async fn picked(name: &str, route: Route) -> (Core, Arc<Mutex<Edge>>) {
    let (core, edge) = core_on(name, route).await;
    let list = r#"{"semesters":[{"id":"AP1","name":"Fall"}],"update_time":7}"#;
    fs::write(core.at(SEMESTERS), list).unwrap();
    fs::write(core.at(SELECTED), r#""AP1""#).unwrap();
    (core, edge)
}

fn paths(edge: &Mutex<Edge>) -> Vec<String> {
    let edge = edge.lock().unwrap();
    let vtop = edge.requests.iter().filter(|r| r.path.starts_with("vtop:"));
    vtop.map(|r| r.path.clone()).collect()
}

fn can(edge: &Mutex<Edge>, path: &str, status: u16, body: Value) {
    let mut edge = edge.lock().unwrap();
    edge.canned
        .entry(path.into())
        .or_default()
        .push_back((status, body));
}

fn attendance() -> Value {
    serde_json::from_str(ATTENDANCE).unwrap()
}

#[test]
fn a_dropped_sweep_leaves_no_pages_behind() {
    let core = Core::for_test(std::env::temp_dir());
    let key = |flow: &str, name: &str| (flow.to_string(), name.to_string());
    core.shared
        .routes()
        .prefetched
        .insert(key("other", "marks"), json!(1));
    {
        let _kept = Prefetched {
            shared: &core.shared,
            flow: "f",
        };
        // The batch's pages, then the sweep cancelled before their fetches took them.
        let mut routes = core.shared.routes();
        routes.prefetched.insert(key("f", "attendance"), json!(2));
        routes.prefetched.insert(key("f", "marks"), json!(3));
    }
    let left: Vec<_> = core.shared.routes().prefetched.keys().cloned().collect();
    assert_eq!(left, [key("other", "marks")], "another flow's batch stays");
}

#[tokio::test]
async fn one_round_trip_caches_the_good_pages_and_reports_the_bad() {
    let (core, edge) = picked("batch-mixed", Route::Server).await;
    let gate = consent::tests::yes(&core);
    let answer = json!({ "data": [{ "data": attendance() }, { "code": "vtop_unavailable", "error": "slow" }] });
    can(&edge, FETCH_BATCH, 200, answer);
    let names = vec!["attendance".to_string(), "marks".to_string()];
    let fetched = core.fetch_pages("f".into(), names).await.unwrap();
    assert_eq!(fetched[0].error, None);
    assert_eq!(
        fetched[1].error,
        Some(CoreError::VtopUnavailable {
            reason: "slow".into()
        })
    );
    assert_eq!(paths(&edge), [FETCH_BATCH]);
    assert_eq!(gate.asks(), 1, "asked once for the batch");
    let body = &edge.lock().unwrap().requests.last().unwrap().body.clone();
    assert_eq!(body["semester"], "AP1");
    assert_eq!(
        body["pages"],
        json!([{ "name": "attendance" }, { "name": "marks" }])
    );
    let saved: Value =
        serde_json::from_slice(&fs::read(core.at(format!("{PAGES}/AP1/attendance.json"))).unwrap())
            .unwrap();
    assert_eq!(saved, attendance());
    assert!(core.shared.routes().prefetched.is_empty());
}

#[tokio::test]
async fn an_old_server_gets_page_by_page() {
    // A server without `vtop:fetchBatch`.
    let (core, edge) = picked("batch-old", Route::Server).await;
    let _gate = consent::tests::yes(&core);
    can(&edge, "vtop:fetch", 200, json!({ "data": attendance() }));
    let fetched = core
        .fetch_pages("f".into(), vec!["attendance".into()])
        .await
        .unwrap();
    assert_eq!(fetched[0].error, None);
    assert_eq!(paths(&edge), [FETCH_BATCH, "vtop:fetch"]);
    assert!(core.route_status("f".into()).skipped.is_empty(), "no skip");
    assert!(core.at(format!("{PAGES}/AP1/attendance.json")).exists());
}

#[tokio::test]
async fn a_page_without_a_batch_is_refused_on_its_own() {
    let (core, edge) = picked("batch-unknown", Route::Server).await;
    let _gate = consent::tests::yes(&core);
    can(
        &edge,
        FETCH_BATCH,
        200,
        json!({ "data": [{ "data": attendance() }] }),
    );
    let names = vec!["attendance".to_string(), "biometric".to_string()];
    let fetched = core.fetch_pages("f".into(), names).await.unwrap();
    assert_eq!(fetched[0].error, None);
    assert!(matches!(fetched[1].error, Some(CoreError::Other { .. })));
}

#[test]
fn batched_pages_are_engine_pages() {
    struct Names(Vec<&'static str>);
    impl vtop_core::spec::Visit for Names {
        fn page<T: serde::Serialize + Send + 'static>(
            &mut self,
            spec: &'static vtop_core::spec::PageSpec<T>,
        ) {
            self.0.push(spec.name);
        }
    }
    let mut names = Names(Vec::new());
    vtop_core::spec::each(&mut names);
    assert!(BATCHED.iter().all(|name| names.0.contains(name)));
}
