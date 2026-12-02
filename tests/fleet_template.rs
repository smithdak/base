//! W-0069: the fleet workflow template is structurally sound and carries no token literal.

use std::fs;
use std::path::Path;

fn read(relative: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
        .expect("file is readable")
}

#[test]
fn workflow_template_has_required_steps_and_read_only_permissions() {
    let text = read("templates/fleet/fleet.yml");
    let value: serde_yaml::Value = serde_yaml::from_str(&text).expect("template is valid YAML");

    assert_eq!(
        value["permissions"]["contents"].as_str(),
        Some("read"),
        "the workflow must request read-only contents"
    );

    let steps = value["jobs"]["fleet"]["steps"]
        .as_sequence()
        .expect("fleet job has steps");
    let runs: Vec<&str> = steps
        .iter()
        .filter_map(|step| step["run"].as_str())
        .collect();
    let joined = runs.join("\n");
    assert!(joined.contains("fleet scan"), "missing fleet scan step");
    assert!(
        joined.contains("fleet policy --check"),
        "missing policy gate"
    );
    assert!(joined.contains("fleet report"), "missing report step");
    assert!(
        joined.contains("sys.exit(1 if report[\"summary\"][\"non_compliant\"] else 0)"),
        "the policy step must fail the job on a violation"
    );

    assert!(
        steps.iter().any(|step| step["with"]["name"]
            .as_str()
            .is_some_and(|name| name == "base-fleet-report")),
        "report artifact upload is missing"
    );

    assert!(
        text.contains("${{ secrets.BASE_FLEET_TOKEN }}"),
        "the token must come from a secret"
    );
    assert!(!text.contains("ghp_"), "no token literal may appear");
    assert!(
        !text.contains("github_pat_"),
        "no personal access token literal may appear"
    );
}

#[test]
fn fleet_docs_mark_the_live_path_unverified() {
    let docs = read("docs/FLEET.md");
    assert!(docs.contains("unverified"));
    assert!(docs.contains("BASE_FLEET_TOKEN"));
    assert!(docs.contains("--offline"));
}
