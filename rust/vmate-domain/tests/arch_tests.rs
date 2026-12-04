//! Mechanical architecture guardrails for the Rust workspace.
//!
//! These tests inspect the workspace dependency graph (`cargo metadata` / `cargo tree`) and source
//! tree to enforce crate boundaries so accidental server/OS dependencies fail fast in CI.

#![expect(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "architecture tests invoke cargo and scan workspace sources"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("vmate-domain sits inside rust/ workspace")
        .to_path_buf()
}

fn cargo_metadata_no_deps() -> Value {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(workspace_dir())
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("parse cargo metadata JSON")
}

fn normal_dep_tree(package: &str) -> BTreeSet<String> {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree", "-p", package, "-e", "normal", "--prefix", "none", "--format", "{p}",
        ])
        .current_dir(workspace_dir())
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree -p {package} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn phone_crates_never_pull_server_or_root_bundle_normal_deps() {
    const FORBIDDEN: [&str; 5] = ["tokio", "reqwest", "axum", "vmate-server", "webpki-roots"];

    for pkg in ["vmate-ffi", "vmate-core"] {
        let deps = normal_dep_tree(pkg);
        let hits: Vec<&str> = FORBIDDEN
            .into_iter()
            .filter(|banned| deps.contains(*banned))
            .collect();
        assert!(
            hits.is_empty(),
            "{pkg} normal dependency tree must not include forbidden crates: {hits:?}"
        );
    }
}

#[test]
fn vtop_analytics_workspace_dependencies_are_only_vtop_proto() {
    let metadata = cargo_metadata_no_deps();
    let packages = metadata["packages"]
        .as_array()
        .expect("metadata.packages array");
    let workspace_names: BTreeSet<&str> = packages
        .iter()
        .filter_map(|pkg| pkg["name"].as_str())
        .collect();

    let analytics = packages
        .iter()
        .find(|pkg| pkg["name"].as_str() == Some("vtop-analytics"))
        .expect("vtop-analytics in workspace metadata");

    let workspace_deps: BTreeSet<&str> = analytics["dependencies"]
        .as_array()
        .expect("vtop-analytics dependencies")
        .iter()
        .filter(|dep| dep["kind"].is_null())
        .filter_map(|dep| dep["name"].as_str())
        .filter(|name| workspace_names.contains(name))
        .collect();

    assert_eq!(
        workspace_deps,
        BTreeSet::from(["vtop-proto"]),
        "vtop-analytics normal workspace dependencies must be only vtop-proto"
    );
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read directory") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn vmate_core_src_has_no_target_os_cfgs() {
    let core_src = workspace_dir().join("vmate-core/src");
    let mut files = Vec::new();
    collect_rs_files(&core_src, &mut files);
    assert!(
        !files.is_empty(),
        "expected Rust source files under {}",
        core_src.display()
    );

    let mut offenders = Vec::new();
    for path in files {
        let src = std::fs::read_to_string(&path).expect("read vmate-core source file");
        for (idx, line) in src.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            if trimmed.contains("target_os") && trimmed.contains("cfg") {
                offenders.push(format!("{}:{}: {trimmed}", path.display(), idx + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "vmate-core/src must remain platform-neutral (zero #[cfg(target_os = ...)]):\n{}",
        offenders.join("\n")
    );
}
