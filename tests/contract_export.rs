//! C8 — `base.canon-export/v1` contract (docs/v3/CONTRACT.md §10).
//!
//! Proves the runtime-interface projection is deterministic, digest-shaped, project-scoped, and
//! reports a class plus per-surface fidelity for every active target.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("base binary runs")
}

fn export(args: &[&str]) -> Value {
    let mut argv = vec!["canon", "export"];
    argv.extend_from_slice(args);
    argv.push("--json");
    let output = run(&argv);
    assert!(
        output.status.success(),
        "export failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("export emits valid JSON")
}

#[test]
fn export_is_byte_deterministic_without_stamp() {
    let first = run(&["canon", "export", "--json"]);
    let second = run(&["canon", "export", "--json"]);
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(
        first.stdout, second.stdout,
        "export must be a pure function of the repository"
    );
    let value: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert!(
        value.get("generated_at").is_none(),
        "generated_at is opt-in"
    );
}

#[test]
fn export_carries_schema_digest_sorted_definitions_and_targets() {
    let value = export(&[]);
    assert_eq!(value["schema"], "base.canon-export/v1");

    let digest = value["config_digest"].as_str().expect("config_digest");
    assert!(digest.starts_with("sha256:"), "digest must be typed");
    assert_eq!(digest.len(), "sha256:".len() + 64);

    let definitions = value["definitions"].as_array().expect("definitions");
    assert!(!definitions.is_empty(), "this repo composes definitions");

    let mut previous: Option<(String, String)> = None;
    for definition in definitions {
        let key = (
            definition["kind"].as_str().expect("kind").to_owned(),
            definition["id"].as_str().expect("id").to_owned(),
        );
        if let Some(prior) = &previous {
            assert!(prior <= &key, "definitions must sort by (kind, id)");
        }
        previous = Some(key);

        let tier = definition["source_tier"].as_str().expect("source_tier");
        assert!(
            tier == "project" || tier == "global" || tier.starts_with("pack:"),
            "unexpected source tier `{tier}`"
        );
        assert!(
            definition["frontmatter"].is_object(),
            "frontmatter projects as an object"
        );
        assert!(definition["resources"].is_array());
    }

    let targets = value["targets"].as_object().expect("targets");
    assert!(
        targets.len() >= 6,
        "the repository declares at least the six render targets"
    );
    for (name, target) in targets {
        let class = target["class"].as_str().expect("class");
        assert!(
            class == "render" || class == "runtime",
            "`{name}` has unknown adapter class `{class}`"
        );
        let surfaces = target["surfaces"].as_object().expect("surfaces");
        assert!(!surfaces.is_empty(), "`{name}` claims surfaces");
        for fidelity in surfaces.values() {
            let fidelity = fidelity.as_str().expect("fidelity string");
            assert!(
                [
                    "native",
                    "native-hook",
                    "partial-hook",
                    "hybrid-hook",
                    "assisted",
                    "advisory"
                ]
                .contains(&fidelity),
                "unknown fidelity `{fidelity}`"
            );
        }
    }
}

#[test]
fn export_body_paths_resolve_inside_the_repository() {
    let value = export(&[]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for definition in value["definitions"].as_array().unwrap() {
        let path = definition["body_path"].as_str().expect("body_path");
        if path.starts_with("<global>/") {
            continue;
        }
        assert!(!path.contains('\\'), "body_path is POSIX: `{path}`");
        assert!(root.join(path).is_file(), "body_path `{path}` must exist");
    }
}

#[test]
fn stamp_adds_generated_at_without_changing_the_projection() {
    let plain = export(&[]);
    let stamped = export(&["--stamp"]);
    assert!(
        stamped["generated_at"].is_string(),
        "--stamp adds generated_at"
    );

    let mut plain = plain;
    let generated = stamped["generated_at"].clone();
    plain["generated_at"] = generated;
    assert_eq!(plain, stamped, "--stamp changes nothing else");
}

#[test]
fn target_filter_narrows_and_rejects_unknown_targets() {
    let cursor = export(&["--target", "cursor"]);
    let targets = cursor["targets"].as_object().unwrap();
    assert_eq!(targets.len(), 1);
    assert!(targets.contains_key("cursor"));

    let rejected = run(&["canon", "export", "--target", "not-a-harness", "--json"]);
    assert!(!rejected.status.success(), "unknown target must fail");
}
