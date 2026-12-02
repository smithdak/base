//! W-0059 integration: ingest then report in all three formats.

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

const EVENTS: &str = concat!(
    r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:00.000Z","type":"session.tool","attrs":{"tool":"Bash","capability":"shell.exec","decision":"deny","rule_id":"guard-shell"}}"#,
    "\n",
    r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:01.000Z","type":"verifier.result","run":"r1","work_item":"W-0001","attrs":{"suite":"base","outcome":"pass","checks_total":1,"checks_failed":0,"duration_ms":5}}"#,
    "\n",
);

#[test]
fn report_renders_text_json_and_html() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let init = base(project.path(), home.path(), &["init", "--project"]);
    assert!(init.status.success());

    let spool = project.path().join(".base/observe/spool");
    fs::create_dir_all(&spool).unwrap();
    fs::write(spool.join("s.jsonl"), EVENTS).unwrap();
    let ingest = base(
        project.path(),
        home.path(),
        &["observe", "ingest", "--json"],
    );
    assert!(ingest.status.success());

    let json = base(
        project.path(),
        home.path(),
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
        json.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&json.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json report");
    assert_eq!(report["schema"], "base.metrics.report/v1");
    let metrics = report["metrics"].as_array().expect("metrics");
    assert!(metrics.len() >= 6);
    assert_eq!(report["diagnostics"]["self_asserted_events"], 1);
    let grouped = metrics
        .iter()
        .find(|m| m["id"] == "gate_block_rate" && m["value"].is_number())
        .expect("grouped deny rate");
    assert_eq!(grouped["group"]["value"], "guard-shell");
    assert_eq!(grouped["value"], 100.0);

    let text = base(
        project.path(),
        home.path(),
        &["observe", "report", "--since", "2026-01-01"],
    );
    assert!(text.status.success());
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains("Base observe report"));
    assert!(text.contains("gate_block_rate[rule_id=guard-shell]"));
    assert!(text.contains("inconclusive"));

    let html = base(
        project.path(),
        home.path(),
        &[
            "observe",
            "report",
            "--format",
            "html",
            "--since",
            "2026-01-01",
        ],
    );
    assert!(html.status.success());
    let html = String::from_utf8_lossy(&html.stdout);
    assert!(html.contains("<table"));
    assert!(html.contains("inconclusive"));
    assert!(html.contains("self_asserted=1"));
    assert!(!html.contains("<script"));
}
