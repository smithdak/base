//! W-0074 integration: descriptor, spawn contract, event stream, and exit mapping.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use base_cli::run::descriptor::{self, EventSource};
use base_cli::run::protocol::{self, RunContext, RunnerOutcome};

fn python_command() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runners/scripted.py")
}

fn write_descriptor(root: &Path, extra: &str) {
    let dir = root.join(".base/runners");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("scripted.toml"),
        format!(
            "schema = \"base.runner/v1\"\nname = \"scripted\"\ncommand = \"{}\"\n\
             args = [\"{}\", \"--work-item\", \"{{work_item}}\", \"--event-file\", \"{{event_file}}\"]\n\
             cwd = \"{{repo}}\"\nevent-source = \"file\"\nevent-file = \"{{run_dir}}/session.jsonl\"\n\
             heartbeat-seconds = 30\ncapabilities = [\"fs.read\"]\n{extra}",
            python_command(),
            script().display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
}

#[test]
fn descriptor_loads_validates_and_rejects_unknown_keys() {
    let root = TempDir::new().unwrap();
    write_descriptor(root.path(), "");
    let loaded = descriptor::load(root.path(), "scripted").unwrap();
    assert_eq!(loaded.name, "scripted");
    assert_eq!(loaded.event_source, EventSource::File);
    assert_eq!(loaded.heartbeat_seconds, 30);
    assert_eq!(descriptor::list(root.path()).unwrap(), vec!["scripted"]);

    write_descriptor(root.path(), "unexpected = true\n");
    assert!(descriptor::load(root.path(), "scripted").is_err());
}

#[test]
fn spawn_runs_the_script_and_streams_valid_events() {
    let root = TempDir::new().unwrap();
    write_descriptor(root.path(), "");
    let loaded = descriptor::load(root.path(), "scripted").unwrap();
    let run_dir = root.path().join(".base/runs/test-run");
    fs::create_dir_all(&run_dir).unwrap();

    let context = RunContext {
        repo: root.path().to_path_buf(),
        run_id: "test-run".to_owned(),
        run_dir: run_dir.clone(),
        work_item: "W-0074".to_owned(),
        session: Some("v3-runtime".to_owned()),
        budget_usd: Some("5.00".to_owned()),
        resume: false,
    };

    let mut command = protocol::child_command(&loaded, &context).unwrap();
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "BASE_SIGNING_KEY" && value.is_none()),
        "signing keys must be scrubbed from the child environment"
    );
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "BASE_ATTEST_KEY" && value.is_none())
    );
    let output = command.output().expect("scripted runner spawns");
    assert!(
        output.status.success(),
        "runner failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let events = protocol::read_events(&run_dir.join("session.jsonl")).unwrap();
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec!["run.start", "session.tool", "verifier.result", "run.end"]
    );
    assert_eq!(events[0].work_item.as_deref(), Some("W-0074"));
}

#[test]
fn tokens_substitute_and_exit_codes_map() {
    let context = RunContext {
        repo: PathBuf::from("/repo"),
        run_id: "run-1".to_owned(),
        run_dir: PathBuf::from("/repo/.base/runs/run-1"),
        work_item: "W-0001".to_owned(),
        session: None,
        budget_usd: None,
        resume: false,
    };
    assert_eq!(
        protocol::substitute("{work_item}@{run_id}", &context, None).unwrap(),
        "W-0001@run-1"
    );
    assert!(
        protocol::substitute("{unknown}", &context, None).is_err(),
        "unknown tokens must not pass through"
    );

    assert_eq!(protocol::map_exit(Some(0)), RunnerOutcome::Completed);
    assert_eq!(protocol::map_exit(Some(10)), RunnerOutcome::PolicyDenied);
    assert_eq!(protocol::map_exit(Some(20)), RunnerOutcome::BudgetExceeded);
    assert_eq!(protocol::map_exit(Some(30)), RunnerOutcome::Failure);
    assert_eq!(protocol::map_exit(Some(40)), RunnerOutcome::Timeout);
    assert_eq!(protocol::map_exit(Some(7)), RunnerOutcome::Other(7));
    assert!(protocol::map_exit(Some(7)).is_failure());
}
