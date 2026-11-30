use convex_sync_types::QueryId;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::convex::{
    base_client::{FunctionResult, QueryResults, SubscriberId},
    value::ConvexValue as Value,
};

#[test]
fn test_query_results() {
    let q = QueryId::new;
    let s = SubscriberId;

    let qr = QueryResults {
        results: BTreeMap::from([
            (q(0), FunctionResult::Value(Value(json!(null)))),
            (q(1), FunctionResult::Value(Value(json!(5.0)))),
        ]),
        subscribers: BTreeSet::from([s(q(0), 0), s(q(0), 1), s(q(1), 0), s(q(2), 0)]),
    };
    assert_eq!(
        qr.get(&s(q(0), 0)),
        Some(&FunctionResult::Value(Value(json!(null))))
    );
    assert_eq!(
        qr.get(&s(q(0), 1)),
        Some(&FunctionResult::Value(Value(json!(null))))
    );
    assert_eq!(
        qr.get(&s(q(1), 0)),
        Some(&FunctionResult::Value(Value(json!(5.0))))
    );
    assert_eq!(qr.get(&s(q(2), 0)), None,);
    assert_eq!(qr.len(), 4);
    assert!(!qr.is_empty());
    let v: Vec<_> = qr.iter().collect();
    assert_eq!(
        v,
        vec![
            (
                &s(q(0), 0),
                Some(&FunctionResult::Value(Value(json!(null))))
            ),
            (
                &s(q(0), 1),
                Some(&FunctionResult::Value(Value(json!(null))))
            ),
            (&s(q(1), 0), Some(&FunctionResult::Value(Value(json!(5.0))))),
            (&s(q(2), 0), None),
        ],
    );
}
