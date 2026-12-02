//! W-0075 integration: start, receipt, status, dry-run, abort.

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

fn setup(project: &Path, home: &Path) -> String {
    assert!(base(project, home, &["init", "--project"]).status.success());
    let created = base(
        project,
        home,
        &["work", "new", "Run supervisor test", "--json"],
    );
    assert!(
        created.status.success(),
        "work new failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let runners = project.join(".base/runners");
    fs::create_dir_all(&runners).unwrap();
    fs::write(
        runners.join("scripted.toml"),
        format!(
            "schema = \"base.runner/v1\"\nname = \"scripted\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--event-file\", \"{{event_file}}\"]\n\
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
fn start_records_a_receipt_and_status_finds_it() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path());

    let started = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "scripted", "--budget", "5", "--json",
        ],
    );
    assert!(
        started.status.success(),
        "start failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&started.stdout).expect("json");
    assert_eq!(receipt["outcome"], "completed");
    assert_eq!(receipt["events"], 4);
    assert_eq!(receipt["exit_code"], 0);
    assert_eq!(receipt["budget_usd"], 5.0);
    assert_eq!(receipt["work_item"], item);

    let run_dir = project
        .path()
        .join(".base/runs")
        .join(receipt["run"].as_str().unwrap());
    assert!(run_dir.join("run.json").is_file());
    assert!(run_dir.join("session.jsonl").is_file());

    let status = base(project.path(), home.path(), &["run", "status", "--json"]);
    assert!(status.status.success());
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).expect("json");
    assert_eq!(status["run"], receipt["run"]);

    let duplicate = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "scripted", "--budget", "5",
        ],
    );
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("already exists"));
}

#[test]
fn budget_is_required_and_dry_run_writes_nothing() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path());

    let no_budget = base(
        project.path(),
        home.path(),
        &["run", "start", &item, "--runner", "scripted"],
    );
    assert!(!no_budget.status.success());
    assert!(String::from_utf8_lossy(&no_budget.stderr).contains("--budget"));

    let dry = base(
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
            "--dry-run",
            "--json",
        ],
    );
    assert!(dry.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&dry.stdout).expect("json");
    assert_eq!(receipt["dry_run"], true);
    assert_eq!(receipt["outcome"], "planned");
    assert!(
        !project
            .path()
            .join(".base/runs")
            .join(receipt["run"].as_str().unwrap())
            .exists(),
        "dry run must not create the run folder"
    );
}

#[test]
fn abort_refuses_finished_runs_and_marks_incomplete_ones() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path());

    let started = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "scripted", "--budget", "5", "--json",
        ],
    );
    assert!(started.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&started.stdout).expect("json");
    let run = receipt["run"].as_str().unwrap();
    let finished = base(
        project.path(),
        home.path(),
        &["run", "abort", run, "--json"],
    );
    assert!(!finished.status.success());
    assert!(String::from_utf8_lossy(&finished.stderr).contains("already finished"));

    // An incomplete receipt (as left by an interrupted supervisor) can be aborted.
    let manual = project.path().join(".base/runs/manual-run");
    fs::create_dir_all(&manual).unwrap();
    fs::write(
        manual.join("run.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": "base.run/v1",
            "run": "manual-run",
            "work_item": item,
            "runner": "scripted",
            "started_at": "2026-12-02T12:00:00.000Z",
            "outcome": "running",
            "events": 0,
            "budget_usd": 5.0,
            "dry_run": false
        }))
        .unwrap(),
    )
    .unwrap();
    let aborted = base(
        project.path(),
        home.path(),
        &[
            "run",
            "abort",
            "manual-run",
            "--reason",
            "test abort",
            "--json",
        ],
    );
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        String::from_utf8_lossy(&aborted.stderr)
    );
    let aborted: serde_json::Value = serde_json::from_slice(&aborted.stdout).expect("json");
    assert_eq!(aborted["outcome"], "aborted");
    assert_eq!(aborted["reason"], "test abort");
}

#[test]
fn abort_kills_a_live_runner_and_the_receipt_stays_aborted() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path());

    let sleepy = project.path().join(".base/runners/sleepy.toml");
    fs::write(
        &sleepy,
        format!(
            "schema = \"base.runner/v1\"\nname = \"sleepy\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--event-file\", \"{{event_file}}\", \"--scenario\", \"sleepy\"]\n\
             cwd = \"{{repo}}\"\nevent-source = \"file\"\nevent-file = \"{{run_dir}}/session.jsonl\"\n\
             heartbeat-seconds = 30\ncapabilities = [\"fs.read\"]\n",
            python(),
            script()
        ),
    )
    .unwrap();

    let starter = Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(project.path())
        .args([
            "run", "start", &item, "--runner", "sleepy", "--budget", "5", "--json",
        ])
        .env("BASE_HOME", home.path())
        .env_remove("BASE_SESSION")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start spawns");

    std::thread::sleep(std::time::Duration::from_millis(1500));
    let runs = project.path().join(".base/runs");
    let slug = fs::read_dir(&runs)
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .expect("a run folder exists");

    let aborted = base(
        project.path(),
        home.path(),
        &[
            "run",
            "abort",
            &slug,
            "--reason",
            "operator kill switch",
            "--json",
        ],
    );
    assert!(
        aborted.status.success(),
        "abort failed: {}",
        String::from_utf8_lossy(&aborted.stderr)
    );

    let started = starter.wait_with_output().expect("start finishes");
    assert!(
        !started.status.success(),
        "an aborted run must exit non-zero"
    );

    let receipt: serde_json::Value = serde_json::from_slice(
        &fs::read(runs.join(&slug).join("run.json")).expect("receipt exists"),
    )
    .expect("receipt json");
    assert_eq!(
        receipt["outcome"], "aborted",
        "the supervisor overwrote the abort: {receipt}"
    );
    assert!(receipt["finished_at"].is_string());
}
