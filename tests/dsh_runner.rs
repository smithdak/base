//! W-0079 integration: the DSH adapter consumes canon export and runs under Base.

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

fn wrapper() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("integrations/dsh/runner.py")
        .display()
        .to_string()
        .replace('\\', "/")
}

fn setup(project: &Path, home: &Path, live: bool) -> String {
    assert!(base(project, home, &["init", "--project"]).status.success());
    assert!(
        base(
            project,
            home,
            &["work", "new", "DSH adapter test", "--json"]
        )
        .status
        .success()
    );
    let runners = project.join(".base/runners");
    fs::create_dir_all(&runners).unwrap();
    let live_arg = if live { ", \"--live\"" } else { "" };
    fs::write(
        runners.join("dsh.toml"),
        format!(
            "schema = \"base.runner/v1\"\nname = \"dsh\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--event-file\", \"{{event_file}}\", \"--canon-file\", \"{{run_dir}}/canon.json\", \"--base\", \"{}\"{}]\n\
             cwd = \"{{repo}}\"\nevent-source = \"file\"\nevent-file = \"{{run_dir}}/session.jsonl\"\n\
             heartbeat-seconds = 60\ncapabilities = [\"fs.read\"]\n",
            python(),
            wrapper(),
            env!("CARGO_BIN_EXE_base").replace('\\', "/"),
            live_arg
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
fn probe_mode_consumes_canon_and_emits_valid_events() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path(), false);

    let started = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "dsh", "--budget", "5", "--json",
        ],
    );
    assert!(
        started.status.success(),
        "probe run failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&started.stdout).expect("json");
    assert_eq!(receipt["outcome"], "completed");
    assert_eq!(receipt["events"], 3);
    assert_eq!(receipt["cost_incomplete"], false);

    let run_dir = project
        .path()
        .join(".base/runs")
        .join(receipt["run"].as_str().unwrap());
    let canon: serde_json::Value =
        serde_json::from_slice(&fs::read(run_dir.join("canon.json")).expect("canon.json written"))
            .expect("canon is JSON");
    assert!(
        canon["schema"]
            .as_str()
            .unwrap_or_default()
            .starts_with("base.canon"),
        "unexpected canon schema: {}",
        canon["schema"]
    );

    let session = fs::read_to_string(run_dir.join("session.jsonl")).unwrap();
    assert_eq!(session.lines().count(), 3);
}

#[test]
fn live_mode_reports_a_missing_dsh_cli_instead_of_faking_success() {
    if Command::new("dsh").arg("--version").output().is_ok() {
        // A real DSH CLI would launch a model; this environment does not have one and the test does
        // not spend tokens. The live path is exercised only where the CLI is absent.
        return;
    }
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let item = setup(project.path(), home.path(), true);

    let started = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &item, "--runner", "dsh", "--budget", "5", "--json",
        ],
    );
    assert!(!started.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&started.stdout).expect("json");
    assert_eq!(receipt["outcome"], "failure");
    assert!(
        receipt["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("dsh CLI not found"),
        "receipt must state why: {receipt}"
    );
}
