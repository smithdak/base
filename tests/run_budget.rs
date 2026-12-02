//! W-0076 integration: streaming supervisor kills on a budget breach and meters cost.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Instant;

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

fn python() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

fn script() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runners/scripted.py")
        .display()
        .to_string()
        .replace('\\', "/")
}

fn setup(project: &Path, home: &Path, scenario: &str) -> String {
    assert!(base(project, home, &["init", "--project"]).status.success());
    assert!(
        base(project, home, &["work", "new", "Budget test", "--json"])
            .status
            .success()
    );
    let runners = project.join(".base/runners");
    fs::create_dir_all(&runners).unwrap();
    fs::write(
        runners.join("scripted.toml"),
        format!(
            "schema = \"base.runner/v1\"\nname = \"scripted\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--event-file\", \"{{event_file}}\", \"--scenario\", \"{scenario}\"]\n\
             cwd = \"{{repo}}\"\nevent-source = \"file\"\nevent-file = \"{{run_dir}}/session.jsonl\"\n\
             heartbeat-seconds = 30\ncapabilities = [\"fs.read\"]\n",
            python(),
            script()
        ),
    )
    .unwrap();
    let work = project.join(".base/work");
    let mut items: Vec<String> = fs::read_dir(&work)
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("W-").then_some(name)
        })
        .collect();
    items.sort();
    items[0].split('-').take(2).collect::<Vec<_>>().join("-")
}

#[test]
fn usd_breach_kills_promptly_and_receipts_it() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path(), "spend");

    let started = Instant::now();
    let output = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "scripted", "--budget", "5", "--json",
        ],
    );
    let elapsed = started.elapsed();
    assert!(!output.status.success(), "a breach must exit non-zero");
    assert!(
        elapsed.as_secs() < 15,
        "the runner should be killed promptly, took {elapsed:?}"
    );

    let receipt: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("receipt printed before the failure");
    assert_eq!(receipt["outcome"], "budget-exceeded");
    assert_eq!(receipt["budget_exceeded"], true);
    assert_eq!(receipt["spent_usd"], 6.0);
    assert_eq!(receipt["tokens_in"], 1000);
    assert_eq!(receipt["tokens_out"], 500);
}

#[test]
fn token_cap_uses_the_same_abort_path() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path(), "tokens");

    let output = base(
        project.path(),
        home.path(),
        &[
            "run",
            "start",
            &item,
            "--runner",
            "scripted",
            "--budget",
            "5",
            "--max-tokens",
            "100",
            "--json",
        ],
    );
    assert!(!output.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["outcome"], "budget-exceeded");
    assert_eq!(receipt["budget_exceeded"], true);
}

#[test]
fn missing_usd_pricing_is_flagged_not_invented() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path(), "tokens");

    let output = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "scripted", "--budget", "5", "--json",
        ],
    );
    assert!(
        output.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["outcome"], "completed");
    assert_eq!(receipt["cost_incomplete"], true);
    assert_eq!(receipt["spent_usd"], 0.0);
}
