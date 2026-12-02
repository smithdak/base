//! W-0082 regressions: destructive prune, observe opt-out, fail-closed redaction, retention.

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

fn setup(project: &Path, home: &Path) {
    assert!(base(project, home, &["init", "--project"]).status.success());
}

fn append_config(project: &Path, text: &str) {
    let path = project.join(".base/base.toml");
    let mut config = fs::read_to_string(&path).unwrap();
    config.push_str(text);
    fs::write(path, config).unwrap();
}

fn spool(project: &Path, lines: &[&str]) {
    let dir = project.join(".base/observe/spool");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("s1.jsonl"), lines.join("\n") + "\n").unwrap();
}

#[test]
fn two_digit_year_cutoff_is_rejected_before_deleting_anything() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    setup(project.path(), home.path());
    let events = project.path().join(".base/observe/events");
    fs::create_dir_all(&events).unwrap();
    fs::write(events.join("2026-12-02.jsonl"), "{}\n").unwrap();

    let pruned = base(
        project.path(),
        home.path(),
        &["observe", "prune", "--before", "26-1-1", "--json"],
    );
    assert!(!pruned.status.success());
    assert!(String::from_utf8_lossy(&pruned.stderr).contains("YYYY-MM-DD"));
    assert!(
        events.join("2026-12-02.jsonl").exists(),
        "a rejected cutoff must not delete partitions"
    );
}

#[test]
fn observe_disabled_refuses_ingest_and_report() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    setup(project.path(), home.path());
    append_config(project.path(), "\n[observe]\nenabled = false\n");
    spool(
        project.path(),
        &[
            r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:00.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":"src/lib.rs"}}"#,
        ],
    );

    let ingest = base(
        project.path(),
        home.path(),
        &["observe", "ingest", "--json"],
    );
    assert!(!ingest.status.success());
    assert!(String::from_utf8_lossy(&ingest.stderr).contains("disabled"));
    assert!(
        !project
            .path()
            .join(".base/observe/events/2026-12-02.jsonl")
            .exists(),
        "nothing may be committed while observe is disabled"
    );

    let report = base(
        project.path(),
        home.path(),
        &["observe", "report", "--json"],
    );
    assert!(!report.status.success());
    assert!(String::from_utf8_lossy(&report.stderr).contains("disabled"));
}

#[test]
fn non_string_paths_and_configured_redact_paths_are_dropped() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    setup(project.path(), home.path());
    append_config(
        project.path(),
        "\n[observe]\nredact-paths = [\"secrets/**\"]\n",
    );
    spool(
        project.path(),
        &[
            r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:00.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":"src/lib.rs"}}"#,
            r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:01.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":["secrets/prod.key"]}}"#,
            r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:02.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":"secrets/prod.key"}}"#,
        ],
    );

    let ingested = base(
        project.path(),
        home.path(),
        &["observe", "ingest", "--json"],
    );
    assert!(
        ingested.status.success(),
        "ingest failed: {}",
        String::from_utf8_lossy(&ingested.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&ingested.stdout).expect("json");
    assert_eq!(report["committed"], 1);
    assert_eq!(report["dropped"], 2);
    let store =
        fs::read_to_string(project.path().join(".base/observe/events/2026-12-02.jsonl")).unwrap();
    assert!(!store.contains("secrets/prod.key"));
    assert!(store.contains("src/lib.rs"));
}

#[test]
fn retention_days_sets_the_prune_cutoff() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    setup(project.path(), home.path());
    append_config(project.path(), "\n[observe]\nretention-days = 365\n");
    let events = project.path().join(".base/observe/events");
    fs::create_dir_all(&events).unwrap();
    fs::write(events.join("2026-09-01.jsonl"), "{}\n").unwrap();

    let pruned = base(
        project.path(),
        home.path(),
        &["observe", "prune", "--dry-run", "--json"],
    );
    assert!(pruned.status.success());
    let report: serde_json::Value = serde_json::from_slice(&pruned.stdout).expect("json");
    let expected = (chrono::Utc::now().date_naive() - chrono::Duration::days(365))
        .format("%Y-%m-%d")
        .to_string();
    assert_eq!(report["cutoff"], expected);
    assert!(
        report["deleted"].as_array().unwrap().is_empty(),
        "a 365-day policy must not delete a 2026-09 partition: {report}"
    );
}
