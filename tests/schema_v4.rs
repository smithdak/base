//! W-0081 integration: schema v4 migration is explicit, atomic, and non-enabling.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn base(project: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(project)
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

#[test]
fn upgrade_to_four_writes_observe_false_and_is_idempotent() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    assert!(
        base(project.path(), home.path(), &["init", "--project"])
            .status
            .success()
    );

    let upgraded = base(
        project.path(),
        home.path(),
        &["upgrade", "--to", "4", "--json"],
    );
    assert!(
        upgraded.status.success(),
        "upgrade failed: {}",
        String::from_utf8_lossy(&upgraded.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&upgraded.stdout).expect("json");
    assert_eq!(report["from_version"], 3);
    assert_eq!(report["to_version"], 4);
    assert_eq!(report["new_requires_base"], ">=3.0.0, <4.0.0");
    assert_eq!(report["already_upgraded"], false);

    let config = fs::read_to_string(project.path().join(".base/base.toml")).unwrap();
    assert!(config.contains("version = 4"), "{config}");
    assert!(
        config.contains("requires-base = \">=3.0.0, <4.0.0\""),
        "{config}"
    );
    assert!(config.contains("enabled = false"), "{config}");
    assert!(!config.contains("[fleet]"), "upgrade must not enable fleet");
    assert!(!config.contains("[run]"), "upgrade must not enable run");

    let again = base(
        project.path(),
        home.path(),
        &["upgrade", "--to", "4", "--json"],
    );
    assert!(again.status.success());
    let again: serde_json::Value = serde_json::from_slice(&again.stdout).expect("json");
    assert_eq!(again["already_upgraded"], true);
    assert_eq!(again["changes"].as_array().unwrap().len(), 0);
}

#[test]
fn unsupported_targets_and_downgrades_are_refused() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    assert!(
        base(project.path(), home.path(), &["init", "--project"])
            .status
            .success()
    );
    assert!(
        base(project.path(), home.path(), &["upgrade", "--to", "4"])
            .status
            .success()
    );

    let too_high = base(project.path(), home.path(), &["upgrade", "--to", "5"]);
    assert!(!too_high.status.success());
    assert!(String::from_utf8_lossy(&too_high.stderr).contains("unsupported upgrade target"));

    let downgrade = base(project.path(), home.path(), &["upgrade", "--to", "3"]);
    assert!(!downgrade.status.success());
    assert!(String::from_utf8_lossy(&downgrade.stderr).contains("refusing to downgrade"));
}

#[test]
fn upgrade_with_an_adopted_pack_is_idempotent() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    assert!(
        base(project.path(), home.path(), &["init", "--project"])
            .status
            .success()
    );
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join(".base/packs");
    let adopted = base(
        project.path(),
        home.path(),
        &[
            "adopt",
            "software-delivery",
            "--from",
            packs.to_str().unwrap(),
        ],
    );
    assert!(
        adopted.status.success(),
        "adopt failed: {}",
        String::from_utf8_lossy(&adopted.stderr)
    );

    let first = base(
        project.path(),
        home.path(),
        &["upgrade", "--to", "4", "--json"],
    );
    assert!(
        first.status.success(),
        "first upgrade failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let second = base(
        project.path(),
        home.path(),
        &["upgrade", "--to", "4", "--json"],
    );
    assert!(
        second.status.success(),
        "v4 load must hydrate the lockfile: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&second.stdout).expect("json");
    assert_eq!(report["already_upgraded"], true);
}
