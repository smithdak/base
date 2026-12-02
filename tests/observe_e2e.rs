//! W-0063 E2E: constructed corpora produce exact metric values through the real binary.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

struct Fixture {
    project: TempDir,
    home: TempDir,
    digest: String,
}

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

fn fixture() -> Fixture {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    assert!(
        base(project.path(), home.path(), &["init", "--project"])
            .status
            .success()
    );
    let receipt = project
        .path()
        .join(".base/runs/r1/evidence/verifications/base.json");
    fs::create_dir_all(receipt.parent().unwrap()).unwrap();
    fs::write(&receipt, r#"{"suite":"base","verdict":"pass","checks":[]}"#).unwrap();
    let digest = base_cli::integrity::digest(&fs::read(&receipt).unwrap());
    Fixture {
        project,
        home,
        digest,
    }
}

fn work_move(item: &str) -> String {
    format!(
        r#"{{"schema":"base.event/v1","ts":"2026-06-01T09:00:00.000Z","type":"work.move","work_item":"{item}","attrs":{{"from":"review","to":"done","verdict":"pass"}}}}"#
    )
}

fn verifier(item: &str, outcome: &str, digest: &str, ts: &str) -> String {
    format!(
        r#"{{"schema":"base.event/v1","ts":"{ts}","type":"verifier.result","run":"r1","work_item":"{item}","attrs":{{"suite":"base","outcome":"{outcome}","checks_total":1,"checks_failed":0,"duration_ms":10,"receipt_sha256":"{digest}"}}}}"#
    )
}

fn ingest_and_report(fixture: &Fixture, events: &[String]) -> Value {
    let spool = fixture.project.path().join(".base/observe/spool/e2e.jsonl");
    fs::create_dir_all(spool.parent().unwrap()).unwrap();
    fs::write(&spool, events.join("\n") + "\n").unwrap();
    let ingest = base(
        fixture.project.path(),
        fixture.home.path(),
        &["observe", "ingest", "--json"],
    );
    assert!(
        ingest.status.success(),
        "ingest failed: {}",
        String::from_utf8_lossy(&ingest.stderr)
    );
    let report = base(
        fixture.project.path(),
        fixture.home.path(),
        &[
            "observe",
            "report",
            "--format",
            "json",
            "--since",
            "2026-01-01",
        ],
    );
    assert!(
        report.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&report.stderr)
    );
    serde_json::from_slice(&report.stdout).expect("json report")
}

fn metric<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|metric| metric["id"] == id)
        .unwrap_or_else(|| panic!("metric {id} missing"))
}

#[test]
fn verified_rate_matches_constructed_ground_truth_and_excludes_unsigned() {
    let fixture = fixture();
    let mut events = Vec::new();
    for item in ["W-0101", "W-0102", "W-0103", "W-0104", "W-0105"] {
        events.push(work_move(item));
    }
    for item in ["W-0101", "W-0102", "W-0103", "W-0104"] {
        events.push(verifier(
            item,
            "pass",
            &fixture.digest,
            "2026-06-01T10:00:00.000Z",
        ));
    }
    events.push(verifier(
        "W-0105",
        "fail",
        &fixture.digest,
        "2026-06-01T10:00:00.000Z",
    ));
    // An unsigned pass after the bound failure must not rescue the item.
    events.push(verifier(
        "W-0105",
        "pass",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "2026-06-01T11:00:00.000Z",
    ));

    let report = ingest_and_report(&fixture, &events);
    let rate = metric(&report, "verified_change_rate");
    assert_eq!(rate["status"], "ok");
    assert_eq!(rate["n"], 5);
    assert_eq!(rate["value"], 0.8);
    assert_eq!(report["diagnostics"]["self_asserted_events"], 1);
    // W-0105 has a bound failing result, so it has evidence; it is simply not verified.
    assert_eq!(report["diagnostics"]["items_without_evidence"], 0);
}

#[test]
fn rework_rate_counts_a_bound_failure_before_the_pass() {
    let fixture = fixture();
    let mut events = Vec::new();
    for item in ["W-0201", "W-0202", "W-0203", "W-0204", "W-0205"] {
        events.push(work_move(item));
    }
    for item in ["W-0201", "W-0203", "W-0204", "W-0205"] {
        events.push(verifier(
            item,
            "pass",
            &fixture.digest,
            "2026-06-01T10:00:00.000Z",
        ));
    }
    events.push(verifier(
        "W-0202",
        "fail",
        &fixture.digest,
        "2026-06-01T10:00:00.000Z",
    ));
    events.push(verifier(
        "W-0202",
        "pass",
        &fixture.digest,
        "2026-06-01T11:00:00.000Z",
    ));

    let report = ingest_and_report(&fixture, &events);
    let rework = metric(&report, "rework_rate");
    assert_eq!(rework["status"], "ok");
    assert_eq!(rework["n"], 5);
    assert_eq!(rework["value"], 0.2);
}

#[test]
fn empty_cost_series_is_inconclusive_not_zero() {
    let fixture = fixture();
    let mut events = Vec::new();
    for item in ["W-0301", "W-0302", "W-0303", "W-0304", "W-0305"] {
        events.push(work_move(item));
        events.push(verifier(
            item,
            "pass",
            &fixture.digest,
            "2026-06-01T10:00:00.000Z",
        ));
    }
    let report = ingest_and_report(&fixture, &events);
    let cost = metric(&report, "cost_per_shipped_change");
    assert_eq!(cost["status"], "inconclusive");
    assert_eq!(cost["reason"], "missing_input");
    assert!(cost.get("value").is_none());
}
