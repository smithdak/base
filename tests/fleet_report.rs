//! W-0066 integration: snapshots produce a report with a delta.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::thread::sleep;
use std::time::Duration;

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

fn write_repo(root: &Path, name: &str, version: u32, lock: bool) {
    let base = root.join(name).join(".base");
    fs::create_dir_all(&base).unwrap();
    fs::write(
        base.join("base.toml"),
        format!("version = {version}\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n"),
    )
    .unwrap();
    if lock {
        fs::write(base.join("base.lock"), "version = 1\n").unwrap();
    } else {
        let _ = fs::remove_file(base.join("base.lock"));
    }
}

#[test]
fn report_shows_delta_added_and_removed() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    write_repo(fleet.path(), "repo-a", 3, true);
    write_repo(fleet.path(), "repo-b", 3, true);

    let offline = fleet.path().to_string_lossy().into_owned();
    let first = run(
        fleet.path(),
        home.path(),
        &[
            "fleet",
            "scan",
            "--org",
            "acme",
            "--offline",
            &offline,
            "--json",
        ],
    );
    assert!(first.status.success());

    sleep(Duration::from_millis(20));
    // repo-a regresses to legacy; repo-b disappears; repo-c arrives governed.
    write_repo(fleet.path(), "repo-a", 2, false);
    fs::remove_dir_all(fleet.path().join("repo-b")).unwrap();
    write_repo(fleet.path(), "repo-c", 3, true);

    let second = run(
        fleet.path(),
        home.path(),
        &[
            "fleet",
            "scan",
            "--org",
            "acme",
            "--offline",
            &offline,
            "--json",
        ],
    );
    assert!(second.status.success());

    let report = run(
        fleet.path(),
        home.path(),
        &["fleet", "report", "--format", "json"],
    );
    assert!(
        report.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&report.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&report.stdout).expect("json report");
    assert_eq!(report["schema"], "base.fleet.report/v1");
    assert_eq!(report["current"]["summary"]["total"], 2);
    assert_eq!(report["current"]["summary"]["governed"], 1);
    assert_eq!(report["current"]["summary"]["legacy"], 1);
    assert_eq!(report["delta"]["legacy"], 1);
    assert_eq!(report["delta"]["added"][0], "repo-c");
    assert_eq!(report["delta"]["removed"][0], "repo-b");

    let html = run(
        fleet.path(),
        home.path(),
        &["fleet", "report", "--format", "html"],
    );
    assert!(html.status.success());
    let html = String::from_utf8_lossy(&html.stdout);
    assert!(html.contains("<table"));
    assert!(html.contains("repo-c"));
    assert!(html.contains("+1"));
    assert!(!html.contains("<script"));

    let out = fleet.path().join("report.html");
    let written = run(
        fleet.path(),
        home.path(),
        &[
            "fleet",
            "report",
            "--format",
            "html",
            "--out",
            out.to_str().unwrap(),
        ],
    );
    assert!(written.status.success());
    assert!(out.is_file(), "--out must write the report");
    assert!(written.stdout.is_empty(), "stdout stays clean with --out");
}

#[test]
fn report_without_snapshots_is_an_explicit_error() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let output = run(fleet.path(), home.path(), &["fleet", "report"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no fleet snapshots"));
    assert!(stderr.contains("base fleet scan"));
}
