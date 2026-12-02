//! W-0061 integration: prune keeps the cutoff partition and receipts every run.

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
fn prune_dry_run_then_real_with_receipt() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    assert!(
        base(project.path(), home.path(), &["init", "--project"])
            .status
            .success()
    );

    let events = project.path().join(".base/observe/events");
    fs::create_dir_all(&events).unwrap();
    fs::write(events.join("2026-01-01.jsonl"), "{}\n").unwrap();
    fs::write(events.join("2026-12-02.jsonl"), "{}\n").unwrap();

    let dry = base(
        project.path(),
        home.path(),
        &[
            "observe",
            "prune",
            "--before",
            "2026-06-01",
            "--dry-run",
            "--json",
        ],
    );
    assert!(
        dry.status.success(),
        "prune failed: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&dry.stdout).expect("json");
    assert_eq!(report["deleted"].as_array().unwrap().len(), 1);
    assert!(
        events.join("2026-01-01.jsonl").is_file(),
        "dry run keeps files"
    );
    assert!(
        project
            .path()
            .join(report["receipt"].as_str().unwrap())
            .is_file()
    );

    let real = base(
        project.path(),
        home.path(),
        &["observe", "prune", "--before", "2026-06-01", "--json"],
    );
    assert!(real.status.success());
    let report: serde_json::Value = serde_json::from_slice(&real.stdout).expect("json");
    assert_eq!(report["dry_run"], false);
    assert!(!events.join("2026-01-01.jsonl").exists());
    assert!(
        events.join("2026-12-02.jsonl").is_file(),
        "the cutoff partition survives"
    );
}
