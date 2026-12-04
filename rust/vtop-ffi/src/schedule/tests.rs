//! Tests of the queue, flight and activity. Times come from the test's clock; nothing sleeps.
//! `tests/sweep.rs`, `tests/freshness.rs` and `tests/tries.rs` sit beside them but are their
//! modules' own `tests` (by `#[path]`), so they reach those modules' private items.

mod activity;
mod flight;

use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::queue::RunKey;

fn page_key(page: PageId, semester: Option<&str>) -> RunKey {
    RunKey::Page {
        page,
        item: String::new(),
        semester: semester.map(str::to_owned),
    }
}

fn ap1(page: PageId) -> RunKey {
    page_key(page, Some("AP1"))
}

fn ap2(page: PageId) -> RunKey {
    page_key(page, Some("AP2"))
}
