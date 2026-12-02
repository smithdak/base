//! W-0060 integration: attribution runs against this repository's composed canon.

use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

#[test]
fn attribution_reports_rules_skills_and_cost() {
    let home = TempDir::new().unwrap();

    let json = run(home.path(), &["observe", "attribution", "--json"]);
    assert!(
        json.status.success(),
        "attribution failed: {}",
        String::from_utf8_lossy(&json.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).expect("json report");
    assert_eq!(report["schema"], "base.attribution/v1");
    let rules = report["rules"].as_array().expect("rules");
    assert!(!rules.is_empty(), "this repository composes rules");
    let skills = report["skills"].as_array().expect("skills");
    assert!(!skills.is_empty(), "this repository composes skills");
    assert!(
        skills
            .iter()
            .all(|skill| skill["usage"] == "not-instrumented"),
        "skill usage must not be fabricated"
    );
    for rule in rules {
        assert!(rule["tokens"].as_u64().is_some());
        assert!(rule["scope"] == "always-on" || rule["scope"] == "path-scoped");
    }

    let text = run(home.path(), &["observe", "attribution"]);
    assert!(text.status.success());
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains("Base observe attribution"));
    assert!(text.contains("TOK/DENY"));
    assert!(text.contains("not instrumented"));
}
