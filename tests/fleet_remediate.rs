//! W-0067 integration: plan never mutates; capped apply upgrades legacy checkouts.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn run(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(dir)
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

fn write_v2(root: &Path, name: &str) {
    let base = root.join(name).join(".base");
    fs::create_dir_all(&base).unwrap();
    fs::write(
        base.join("base.toml"),
        "version = 2\nrequires-base = \">=1.0.0, <2.0.0\"\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n",
    )
    .unwrap();
}

fn write_v3(root: &Path, name: &str) {
    let base = root.join(name).join(".base");
    fs::create_dir_all(&base).unwrap();
    fs::write(
        base.join("base.toml"),
        "version = 3\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n",
    )
    .unwrap();
    fs::write(base.join("base.lock"), "version = 1\n").unwrap();
}

#[test]
fn plan_then_capped_apply_upgrades_legacy_checkouts() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    write_v2(fleet.path(), "legacy-a");
    write_v2(fleet.path(), "legacy-b");
    write_v3(fleet.path(), "governed");

    let offline = fleet.path().to_string_lossy().into_owned();
    assert!(
        run(
            fleet.path(),
            home.path(),
            &[
                "fleet",
                "scan",
                "--org",
                "acme",
                "--offline",
                &offline,
                "--json"
            ],
        )
        .status
        .success()
    );

    let planned = run(
        fleet.path(),
        home.path(),
        &["fleet", "remediate", "--plan", "--json"],
    );
    assert!(
        planned.status.success(),
        "plan failed: {}",
        String::from_utf8_lossy(&planned.stderr)
    );
    let plan: serde_json::Value = serde_json::from_slice(&planned.stdout).expect("json");
    assert_eq!(plan["apply"], false);
    assert_eq!(plan["findings"].as_array().unwrap().len(), 2);
    assert_eq!(plan["findings"][0]["action"], "upgrade");
    assert!(plan["applied"].as_array().unwrap().is_empty());
    assert!(
        plan["receipt"]
            .as_str()
            .unwrap()
            .starts_with(".base/fleet/remediation/")
    );
    let legacy_toml = fs::read_to_string(fleet.path().join("legacy-a/.base/base.toml")).unwrap();
    assert!(legacy_toml.contains("version = 2"), "plan must not mutate");

    let applied = run(
        fleet.path(),
        home.path(),
        &[
            "fleet",
            "remediate",
            "--apply",
            "--offline",
            &offline,
            "--max-prs",
            "1",
            "--json",
        ],
    );
    assert!(
        applied.status.success(),
        "apply failed: {}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let applied: serde_json::Value = serde_json::from_slice(&applied.stdout).expect("json");
    let outcomes = applied["applied"].as_array().unwrap();
    assert_eq!(outcomes.len(), 2);
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| outcome["success"] == true)
            .count(),
        1
    );
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["detail"].as_str().unwrap().contains("cap"))
    );
    let upgraded = fs::read_to_string(fleet.path().join("legacy-a/.base/base.toml")).unwrap();
    assert!(
        upgraded.contains("version = 3"),
        "apply upgrades the checkout"
    );
    assert!(fleet.path().join("legacy-a/.base/base.lock").is_file());
}

#[test]
fn apply_without_offline_is_an_explicit_error() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    write_v3(fleet.path(), "governed");
    let offline = fleet.path().to_string_lossy().into_owned();
    assert!(
        run(
            fleet.path(),
            home.path(),
            &[
                "fleet",
                "scan",
                "--org",
                "acme",
                "--offline",
                &offline,
                "--json"
            ],
        )
        .status
        .success()
    );

    let output = run(
        fleet.path(),
        home.path(),
        &["fleet", "remediate", "--apply"],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--offline"));
    assert!(stderr.contains("GitHub PR campaigns"));
}
