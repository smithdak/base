//! W-0078 integration: resume an interrupted run, append events, and deduplicate.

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

fn descriptor(project: &Path, name: &str, scenario: &str) {
    fs::write(
        project.join(".base/runners").join(format!("{name}.toml")),
        format!(
            "schema = \"base.runner/v1\"\nname = \"{name}\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--event-file\", \"{{event_file}}\", \"--scenario\", \"{scenario}\"]\n\
             cwd = \"{{repo}}\"\nevent-source = \"file\"\nevent-file = \"{{run_dir}}/session.jsonl\"\n\
             heartbeat-seconds = 30\ncapabilities = [\"fs.read\"]\n",
            python(),
            script()
        ),
    )
    .unwrap();
}

fn setup(project: &Path, home: &Path) -> String {
    assert!(base(project, home, &["init", "--project"]).status.success());
    assert!(
        base(project, home, &["work", "new", "Resume test", "--json"])
            .status
            .success()
    );
    fs::create_dir_all(project.join(".base/runners")).unwrap();
    descriptor(project, "crash", "crash");
    descriptor(project, "ok", "ok");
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
fn crash_then_resume_appends_and_deduplicates() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path());

    let crashed = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "crash", "--budget", "5", "--json",
        ],
    );
    assert!(!crashed.status.success());
    let crashed: serde_json::Value = serde_json::from_slice(&crashed.stdout).expect("json");
    assert_eq!(crashed["outcome"], "failure");
    assert_eq!(crashed["events"], 1);
    assert_eq!(crashed["resumed"], false);
    let run = crashed["run"].as_str().unwrap().to_owned();

    let resumed = base(
        project.path(),
        home.path(),
        &[
            "run", "resume", &run, "--budget", "5", "--runner", "ok", "--json",
        ],
    );
    assert!(
        resumed.status.success(),
        "resume failed: {}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let resumed: serde_json::Value = serde_json::from_slice(&resumed.stdout).expect("json");
    assert_eq!(resumed["outcome"], "completed");
    assert_eq!(resumed["resumed"], true);
    assert_eq!(
        resumed["events"], 4,
        "the repeated run.start must be deduplicated"
    );

    let session = fs::read_to_string(
        project
            .path()
            .join(".base/runs")
            .join(&run)
            .join("session.jsonl"),
    )
    .unwrap();
    assert_eq!(
        session.lines().count(),
        5,
        "the event file must be appended (1 old + 4 new physical lines)"
    );

    let again = base(
        project.path(),
        home.path(),
        &["run", "resume", &run, "--budget", "5", "--json"],
    );
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("already completed"));
}

#[test]
fn resume_carries_spend_from_a_stdout_runner() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path());

    fs::write(
        project.path().join(".base/runners/stdout.toml"),
        format!(
            "schema = \"base.runner/v1\"\nname = \"stdout\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--scenario\", \"usd4\"]\n\
             cwd = \"{{repo}}\"\nevent-source = \"stdout\"\nheartbeat-seconds = 30\ncapabilities = [\"fs.read\"]\n",
            python(),
            script()
        ),
    )
    .unwrap();

    let first = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "stdout", "--budget", "5", "--json",
        ],
    );
    assert!(!first.status.success());
    let first: serde_json::Value = serde_json::from_slice(&first.stdout).expect("json");
    assert_eq!(first["spent_usd"], 4.0);
    let run = first["run"].as_str().unwrap().to_owned();

    let resumed = base(
        project.path(),
        home.path(),
        &[
            "run", "resume", &run, "--runner", "ok", "--budget", "5", "--json",
        ],
    );
    assert!(
        resumed.status.success(),
        "resume failed: {}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let resumed: serde_json::Value = serde_json::from_slice(&resumed.stdout).expect("json");
    assert_eq!(resumed["outcome"], "completed");
    assert_eq!(
        resumed["spent_usd"], 4.0,
        "prior spend must not reset on resume"
    );
}
