//! Page data older apps cached still reads. `frozen/<versionCode>/` holds the parser snapshots
//! as that release shipped them (copied at each release); each must still read as its spec's
//! type, since the phone's cache and the engine's answers to older apps use these formats.

#![expect(
    clippy::disallowed_methods,
    reason = "frozen snapshot tests read fixture files from tests/frozen"
)]

use std::fs;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;
use vtop_proto::spec::{self, PageSpec, Visit};

/// Snapshots not named after their spec: the spec, or None for one that isn't a whole page.
const RENAMED: [(&str, Option<&str>); 2] = [
    ("grade_view", Some("grades")),
    // One month's entries, a part of academic_calendar's page.
    ("calendar_month", None),
];

/// The frozen files not read yet, with their spec's name.
struct Frozen(Vec<(PathBuf, &'static str)>);

impl Visit for Frozen {
    fn page<T: Serialize + DeserializeOwned + Send + 'static>(
        &mut self,
        spec: &'static PageSpec<T>,
    ) {
        self.0.retain(|(path, name)| {
            if *name != spec.name {
                return true;
            }
            let text = fs::read_to_string(path).expect("frozen file reads");
            if let Err(error) = serde_json::from_str::<T>(&text) {
                panic!(
                    "{} no longer reads as {}: {error}",
                    path.display(),
                    spec.name
                );
            }
            false
        });
    }
}

#[test]
fn every_frozen_page_still_reads() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/frozen");
    let mut frozen = Frozen(Vec::new());
    for release in fs::read_dir(root).expect("tests/frozen exists") {
        for file in fs::read_dir(release.expect("release folder").path()).expect("release reads") {
            let path = file.expect("frozen file").path();
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            let stem = file_name
                .strip_suffix(".expected.json")
                .unwrap_or(file_name);
            let name = match RENAMED.iter().find(|(snapshot, _)| *snapshot == stem) {
                Some((_, Some(name))) => name,
                Some((_, None)) => continue,
                None => spec::names()
                    .into_iter()
                    .find(|name| *name == stem)
                    .unwrap_or_else(|| {
                        panic!("{}: no spec {stem}; add it to RENAMED", path.display())
                    }),
            };
            frozen.0.push((path, name));
        }
    }
    assert!(!frozen.0.is_empty(), "nothing frozen");
    spec::each(&mut frozen);
    assert!(frozen.0.is_empty(), "not read: {:?}", frozen.0);
}
