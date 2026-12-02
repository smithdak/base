//! C1/C2 integration: the real binary ingests spooled events, redacts, and is idempotent.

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
    r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:00.000Z","type":"session.tool","attrs":{"tool":"Write","capability":"fs.write","decision":"allow","path":"src/lib.rs"}}"#,
    "\n",
    r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:01.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":"C:/Users/someone/y.txt"}}"#,
    "\n",
    r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:02.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":".env"}}"#,
    "\n",
    r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:03.000Z","type":"verifier.result","run":"r1","work_item":"W-0057","attrs":{"suite":"base","outcome":"pass","checks_total":1,"checks_failed":0,"duration_ms":10}}"#,
    "\n",
);

#[test]
fn ingest_commits_redacts_and_is_idempotent() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();

    let init = base(project.path(), home.path(), &["init", "--project"]);
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    // Make the redaction rule explicit so the test does not depend on a default deny list.
    let config_path = project.path().join(".base/base.toml");
    let mut config = fs::read_to_string(&config_path).unwrap();
    config.push_str("\n[security]\ndeny-read-paths = [\".env\"]\n");
    fs::write(&config_path, config).unwrap();

    let spool = project.path().join(".base/observe/spool");
    fs::create_dir_all(&spool).unwrap();
    fs::write(spool.join("session-1.jsonl"), EVENTS).unwrap();

    let first = base(
        project.path(),
        home.path(),
        &["observe", "ingest", "--json"],
    );
    assert!(
        first.status.success(),
        "ingest failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&first.stdout).expect("json report");
    assert_eq!(report["committed"], 3, "three events survive redaction");
    assert_eq!(report["dropped"], 1, "the .env event is dropped");

    let store = project.path().join(".base/observe/events/2026-12-02.jsonl");
    let text = fs::read_to_string(&store).expect("store file");
    assert_eq!(text.lines().count(), 3);
    assert!(text.contains(r#""path":"src/lib.rs""#));
    assert!(text.contains(r#""path":"<external>""#));
    assert!(!text.contains(".env"));
    for line in text.lines() {
        let event: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(event["id"].as_str().unwrap().starts_with("sha256:"));
    }

    let second = base(
        project.path(),
        home.path(),
        &["observe", "ingest", "--json"],
    );
    assert!(second.status.success());
    let report: serde_json::Value = serde_json::from_slice(&second.stdout).expect("json report");
    assert_eq!(report["files"], 0, "the spool file was consumed");
    assert_eq!(report["committed"], 0);
    assert_eq!(report["duplicates"], 0);
    assert_eq!(fs::read_to_string(&store).unwrap().lines().count(), 3);
}
