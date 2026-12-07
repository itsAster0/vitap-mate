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
    const FORBIDDEN: [&str; 9] = [
        "tokio",
        "reqwest",
        "axum",
        "vmate-server",
        "webpki-roots",
        "smol",
        "async-net",
        "async-process",
        "async-fs",
    ];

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
fn pure_and_protocol_crates_keep_exact_workspace_dependencies() {
    let metadata = cargo_metadata_no_deps();
    let packages = metadata["packages"]
        .as_array()
        .expect("metadata.packages array");
    let workspace_names: BTreeSet<&str> = packages
        .iter()
        .filter_map(|pkg| pkg["name"].as_str())
        .collect();

    const EXPECTED: [(&str, &[&str]); 5] = [
        ("vtop-proto", &[]),
        ("vitian-proto", &["vtop-proto"]),
        ("convex-client", &[]),
        ("vtop-analytics", &["vtop-proto"]),
        ("vmate-domain", &["vtop-analytics", "vtop-proto"]),
    ];

    for (crate_name, expected_deps) in EXPECTED {
        let pkg = packages
            .iter()
            .find(|pkg| pkg["name"].as_str() == Some(crate_name))
            .unwrap_or_else(|| panic!("{crate_name} in workspace metadata"));

        let workspace_deps: BTreeSet<&str> = pkg["dependencies"]
            .as_array()
            .unwrap_or_else(|| panic!("{crate_name} dependencies"))
            .iter()
            .filter(|dep| dep["kind"].is_null())
            .filter_map(|dep| dep["name"].as_str())
            .filter(|name| workspace_names.contains(name))
            .collect();

        let expected: BTreeSet<&str> = expected_deps.iter().copied().collect();
        assert_eq!(
            workspace_deps, expected,
            "{crate_name} normal workspace dependencies must be exactly {expected:?}"
        );
    }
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

fn has_target_os_cfg(src: &str) -> bool {
    let compact: String = src
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("//"))
        .flat_map(str::chars)
        .filter(|ch| !ch.is_whitespace())
        .collect();
    compact.contains("target_os")
        && (compact.contains("#[cfg(")
            || compact.contains("#![cfg(")
            || compact.contains("#[cfg_attr(")
            || compact.contains("#![cfg_attr(")
            || compact.contains("cfg!("))
}

#[test]
fn platform_neutral_crates_have_no_target_os_cfgs() {
    assert!(has_target_os_cfg("#[cfg(\n    target_os = \"android\"\n)]"));
    assert!(has_target_os_cfg(
        "#[cfg_attr(\n    all(unix, target_os = \"linux\"),\n    allow(dead_code)\n)]"
    ));
    assert!(!has_target_os_cfg("// #[cfg(target_os = \"android\")]"));

    const CRATES: [&str; 4] = ["vmate-core", "vmate-domain", "vtop-analytics", "vtop-proto"];

    let mut offenders = Vec::new();
    for crate_name in CRATES {
        let src_dir = workspace_dir().join(crate_name).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);
        assert!(
            !files.is_empty(),
            "expected Rust source files under {}",
            src_dir.display()
        );
        for path in files {
            let src = std::fs::read_to_string(&path).expect("read crate source file");
            if has_target_os_cfg(&src) {
                offenders.push(path.display().to_string());
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "platform-neutral crates must have zero #[cfg(target_os = ...)]:\n{}",
        offenders.join("\n")
    );
}
