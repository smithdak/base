//! W-0077 integration: high-risk starts are refused, tiers and policy digest are recorded.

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

fn setup(project: &Path, home: &Path) -> Vec<String> {
    assert!(base(project, home, &["init", "--project"]).status.success());
    for name in ["Risk one", "Risk two", "Risk three"] {
        assert!(
            base(project, home, &["work", "new", name, "--json"])
                .status
                .success()
        );
    }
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
    fs::write(
        project.join(".base/run-tiers.toml"),
        "schema = \"base.run.tiers/v1\"\nlow = [\"docs/**\"]\nhigh = [\".github/**\"]\n",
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
    items
        .iter()
        .map(|name| name.split('-').take(2).collect::<Vec<_>>().join("-"))
        .collect()
}

#[test]
fn high_risk_is_refused_unless_allowed() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let items = setup(project.path(), home.path());
    let item = &items[0];

    let refused = base(
        project.path(),
        home.path(),
        &[
            "run",
            "start",
            item,
            "--runner",
            "scripted",
            "--budget",
            "5",
            "--risk-path",
            ".github/workflows/ci.yml",
        ],
    );
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("high-risk"), "got: {stderr}");
    assert!(stderr.contains(".github/workflows/ci.yml"));

    let allowed = base(
        project.path(),
        home.path(),
        &[
            "run",
            "start",
            item,
            "--runner",
            "scripted",
            "--budget",
            "5",
            "--risk-path",
            ".github/workflows/ci.yml",
            "--allow-high-risk",
            "--json",
        ],
    );
    assert!(
        allowed.status.success(),
        "override failed: {}",
        String::from_utf8_lossy(&allowed.stderr)
    );
    let receipt: serde_json::Value = serde_json::from_slice(&allowed.stdout).expect("json");
    assert_eq!(receipt["risk_tier"], "high");
    assert_eq!(receipt["risk_paths"][0], ".github/workflows/ci.yml");
    assert_eq!(receipt["risk_policy_sha256"].as_str().unwrap().len(), 64);
}

#[test]
fn low_and_unknown_scopes_are_recorded() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let items = setup(project.path(), home.path());

    let low = base(
        project.path(),
        home.path(),
        &[
            "run",
            "start",
            &items[1],
            "--runner",
            "scripted",
            "--budget",
            "5",
            "--risk-path",
            "docs/readme.md",
            "--json",
        ],
    );
    assert!(low.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&low.stdout).expect("json");
    assert_eq!(receipt["risk_tier"], "low");

    let unknown = base(
        project.path(),
        home.path(),
        &[
            "run", "start", &items[2], "--runner", "scripted", "--budget", "5", "--json",
        ],
    );
    assert!(unknown.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(&unknown.stdout).expect("json");
    assert_eq!(
        receipt["risk_tier"], "medium",
        "an unknown scope must never default to low"
    );
}

#[test]
fn traversal_and_absolute_spellings_fail_closed_as_high() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let items = setup(project.path(), home.path());

    for spelling in [
        "docs/../.github/workflows/ci.yml",
        "C:/Users/example/.github/workflows/ci.yml",
        "/etc/.github/workflows/ci.yml",
        ".github\\workflows\\ci.yml",
    ] {
        let refused = base(
            project.path(),
            home.path(),
            &[
                "run",
                "start",
                &items[0],
                "--runner",
                "scripted",
                "--budget",
                "5",
                "--risk-path",
                spelling,
                "--dry-run",
            ],
        );
        assert!(
            !refused.status.success(),
            "spelling `{spelling}` should be high-risk: {}",
            String::from_utf8_lossy(&refused.stderr)
        );
        assert!(String::from_utf8_lossy(&refused.stderr).contains("high-risk"));
    }
}
