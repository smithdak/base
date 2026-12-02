//! W-0068 integration: org policy check and plan-only rollout.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn run(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(dir)
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

fn write_repo(root: &Path, name: &str, version: u32, targets: &[&str], packs: &[&str]) {
    let base = root.join(name).join(".base");
    fs::create_dir_all(&base).unwrap();
    let mut toml = format!(
        "version = {version}\ntargets = [{}]\ndefault_branch = \"main\"\n",
        targets
            .iter()
            .map(|target| format!("\"{target}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for pack in packs {
        toml.push_str(&format!(
            "\n[[packs]]\nid = \"{pack}\"\nversion = \"1.2.0\"\ndescription = \"x\"\n"
        ));
    }
    fs::write(base.join("base.toml"), toml).unwrap();
    if version >= 3 {
        fs::write(base.join("base.lock"), "version = 1\n").unwrap();
    }
}

fn policy_file(root: &Path) {
    let fleet = root.join(".base/fleet");
    fs::create_dir_all(&fleet).unwrap();
    fs::write(
        fleet.join("policy.toml"),
        "schema = \"base.fleet.policy/v1\"\nid = \"org-baseline\"\nversion = \"1.0.0\"\n\
         min-schema = 3\nrequired-targets = [\"claude\", \"codex\"]\n\
         required-packs = [\"software-delivery\"]\n",
    )
    .unwrap();
}

#[test]
fn policy_classifies_repos_and_plans_rollout_without_mutating() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    write_repo(
        fleet.path(),
        "good",
        3,
        &["claude", "codex"],
        &["software-delivery"],
    );
    write_repo(
        fleet.path(),
        "low-schema",
        2,
        &["claude", "codex"],
        &["software-delivery"],
    );
    write_repo(
        fleet.path(),
        "no-target",
        3,
        &["claude"],
        &["software-delivery"],
    );
    write_repo(fleet.path(), "no-pack", 3, &["claude", "codex"], &[]);
    fs::create_dir_all(fleet.path().join("unmanaged")).unwrap();
    policy_file(fleet.path());

    let offline = fleet.path().to_string_lossy().into_owned();
    assert!(
        run(
            fleet.path(),
            home.path(),
            &[
                "fleet",
                "scan",
                "--org",
                "acme",
                "--offline",
                &offline,
                "--json"
            ],
        )
        .status
        .success()
    );

    let checked = run(
        fleet.path(),
        home.path(),
        &["fleet", "policy", "--check", "--json"],
    );
    assert!(
        checked.status.success(),
        "check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).expect("json");
    assert_eq!(report["policy"]["id"], "org-baseline");
    assert_eq!(report["policy"]["version"], "1.0.0");
    assert_eq!(report["policy"]["digest"].as_str().unwrap().len(), 64);
    assert_eq!(report["summary"]["total"], 5);
    assert_eq!(report["summary"]["compliant"], 1);
    assert_eq!(report["summary"]["non_compliant"], 4);

    let find = |name: &str| {
        report["repos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|repo| repo["repo"] == name)
            .unwrap()
            .clone()
    };
    assert!(find("good")["compliant"].as_bool().unwrap());
    assert!(
        find("low-schema")["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value.as_str().unwrap().contains("schema 2"))
    );
    assert!(
        find("no-target")["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value.as_str().unwrap().contains("missing target"))
    );
    assert!(
        find("no-pack")["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value.as_str().unwrap().contains("missing pack"))
    );
    assert!(
        find("unmanaged")["violations"][0]
            .as_str()
            .unwrap()
            .contains("not managed")
    );

    let low_before = fs::read_to_string(fleet.path().join("low-schema/.base/base.toml")).unwrap();
    let rolled = run(
        fleet.path(),
        home.path(),
        &["fleet", "policy", "--rollout", "--json"],
    );
    assert!(
        rolled.status.success(),
        "rollout failed: {}",
        String::from_utf8_lossy(&rolled.stderr)
    );
    let plan: serde_json::Value = serde_json::from_slice(&rolled.stdout).expect("json");
    assert_eq!(plan["schema"], "base.fleet.rollout/v1");
    let actions: Vec<&str> = plan["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|action| action["action"].as_str().unwrap())
        .collect();
    assert!(actions.contains(&"upgrade"));
    assert!(actions.contains(&"configure-targets"));
    assert!(actions.contains(&"adopt-packs"));
    assert!(actions.contains(&"onboard"));
    assert!(
        plan["receipt"]
            .as_str()
            .unwrap()
            .starts_with(".base/fleet/rollout/")
    );
    let low_after = fs::read_to_string(fleet.path().join("low-schema/.base/base.toml")).unwrap();
    assert_eq!(low_before, low_after, "rollout must not mutate repos");
}

#[test]
fn policy_pack_mismatch_is_an_error() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    policy_file(fleet.path());
    write_repo(
        fleet.path(),
        "good",
        3,
        &["claude", "codex"],
        &["software-delivery"],
    );
    let offline = fleet.path().to_string_lossy().into_owned();
    assert!(
        run(
            fleet.path(),
            home.path(),
            &[
                "fleet",
                "scan",
                "--org",
                "acme",
                "--offline",
                &offline,
                "--json"
            ],
        )
        .status
        .success()
    );

    let output = run(
        fleet.path(),
        home.path(),
        &["fleet", "policy", "--check", "--pack", "other", "--json"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("policy pack"));
}
