//! W-0070 integration: v2 manifests are sealed, verified, and tamper-evident.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

fn base(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

fn new_pack(home: &Path, id: &str) -> PathBuf {
    let output = base(home, &["pack", "new", id, "--json"]);
    assert!(
        output.status.success(),
        "pack new failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    home.join("canon/packs").join(id)
}

#[test]
fn new_pack_is_v2_sealed_and_verifies() {
    let home = TempDir::new().unwrap();
    let root = new_pack(home.path(), "fixture-pack");

    let manifest = fs::read_to_string(root.join("pack.md")).unwrap();
    assert!(manifest.contains("schema: base.pack/v2"));
    assert!(manifest.contains("checksum: sha256:"));

    let checked = base(
        home.path(),
        &["pack", "check", root.to_str().unwrap(), "--json"],
    );
    assert!(
        checked.status.success(),
        "check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).expect("json");
    assert_eq!(report["schema"], "base.pack/v2");
    assert_eq!(report["dependencies"], 0);
    assert!(report["checksum"].as_str().unwrap().starts_with("sha256:"));
}

#[test]
fn tampering_breaks_the_checksum() {
    let home = TempDir::new().unwrap();
    let root = new_pack(home.path(), "tamper-pack");
    fs::write(
        root.join("knowledge/overview.md"),
        "# changed\n\nThis content changed after sealing.\n",
    )
    .unwrap();

    let checked = base(home.path(), &["pack", "check", root.to_str().unwrap()]);
    assert!(!checked.status.success());
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert!(stderr.contains("checksum mismatch"), "got: {stderr}");
    assert!(stderr.contains("base pack seal"), "the error names the fix");
}

#[test]
fn invalid_dependency_and_unknown_fields_are_rejected() {
    let home = TempDir::new().unwrap();
    let root = new_pack(home.path(), "dep-pack");
    let manifest_path = root.join("pack.md");
    let text = fs::read_to_string(&manifest_path).unwrap();
    let broken = text.replace(
        "dependencies: []",
        "dependencies:\n  - id: other\n    version: not-a-version",
    );
    fs::write(&manifest_path, broken).unwrap();

    let checked = base(home.path(), &["pack", "check", root.to_str().unwrap()]);
    assert!(!checked.status.success());
    assert!(String::from_utf8_lossy(&checked.stderr).contains("invalid version requirement"));

    let text = fs::read_to_string(&manifest_path).unwrap();
    fs::write(
        &manifest_path,
        text.replace("dependencies:", "unknown-field: true\ndependencies:"),
    )
    .unwrap();
    let checked = base(home.path(), &["pack", "check", root.to_str().unwrap()]);
    assert!(!checked.status.success());
}

#[test]
fn legacy_v1_manifest_still_checks() {
    let home = TempDir::new().unwrap();
    let root = home.path().join("v1-pack");
    fs::create_dir_all(root.join("knowledge")).unwrap();
    fs::write(
        root.join("pack.md"),
        "---\nid: v1-pack\nversion: 1.0.0\ndescription: A legacy pack.\n---\n\n# legacy\n",
    )
    .unwrap();
    fs::write(root.join("knowledge/one.md"), "# One\n").unwrap();

    let checked = base(
        home.path(),
        &["pack", "check", root.to_str().unwrap(), "--json"],
    );
    assert!(
        checked.status.success(),
        "v1 check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).expect("json");
    assert!(report["schema"].is_null());
}
