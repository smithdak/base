//! W-0064 integration: offline fleet scan over governed, legacy, and unmanaged repos.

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

fn write_repo(root: &Path, name: &str, version: u32, with_lock: bool) {
    let base_dir = root.join(name).join(".base");
    fs::create_dir_all(&base_dir).unwrap();
    fs::write(
        base_dir.join("base.toml"),
        format!("version = {version}\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n"),
    )
    .unwrap();
    if with_lock {
        fs::write(base_dir.join("base.lock"), "version = 1\n").unwrap();
    }
}

#[test]
fn offline_scan_summarizes_posture() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    write_repo(fleet.path(), "governed-repo", 3, true);
    write_repo(fleet.path(), "legacy-repo", 2, false);
    fs::create_dir_all(fleet.path().join("unmanaged-repo")).unwrap();

    let output = run(
        fleet.path(),
        home.path(),
        &[
            "fleet",
            "scan",
            "--org",
            "acme",
            "--offline",
            fleet.path().to_str().unwrap(),
            "--json",
        ],
    );
    assert!(
        output.status.success(),
        "scan failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let snapshot: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(snapshot["schema"], "base.fleet/v1");
    assert_eq!(snapshot["org"], "acme");
    assert_eq!(snapshot["source"], "offline");
    assert_eq!(snapshot["summary"]["total"], 3);
    assert_eq!(snapshot["summary"]["governed"], 1);
    assert_eq!(snapshot["summary"]["legacy"], 1);
    assert_eq!(snapshot["summary"]["unmanaged"], 1);
    assert_eq!(snapshot["summary"]["errors"], 0);

    let governed = snapshot["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|repo| repo["name"] == "governed-repo")
        .unwrap();
    assert_eq!(governed["status"], "governed");
    assert_eq!(governed["has_lock"], true);
    assert_eq!(governed["targets"][0], "claude");

    let legacy = snapshot["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|repo| repo["name"] == "legacy-repo")
        .unwrap();
    assert_eq!(legacy["status"], "legacy");
}

#[test]
fn live_scan_without_gh_is_an_explicit_error() {
    let dir = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(dir.path())
        .args(["fleet", "scan", "--org", "acme"])
        .env("BASE_HOME", home.path())
        .env("PATH", "")
        .output()
        .expect("base binary runs");
    assert!(
        !output.status.success(),
        "a missing gh must not look like an empty organization"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("gh") || stderr.contains("GitHub CLI"));
}
