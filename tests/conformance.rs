//! Adapter conformance fixtures (`W-0054`, `D-053`).
//!
//! Renders a fixed canonical fixture project to all seven targets and compares every output path
//! against committed goldens. A deliberate adapter change must regenerate the goldens explicitly;
//! accidental drift fails with a target-specific diff.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use base_cli::canon::Canon;
use base_cli::config::{Config, Target};
use base_cli::render::render;

const TARGETS: [Target; 7] = [
    Target::Claude,
    Target::Codex,
    Target::Copilot,
    Target::Cursor,
    Target::Gemini,
    Target::Antigravity,
    Target::Dsh,
];

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/conformance")
}

fn render_fixture() -> BTreeMap<String, Vec<u8>> {
    let root = fixture_root();
    let home = tempfile::tempdir().expect("temp BASE_HOME");
    let config = Config {
        targets: TARGETS.to_vec(),
        ..Config::default()
    };
    let canon = Canon::load(home.path(), &root, &config).expect("fixture canon loads");
    render(&canon, &config).expect("fixture renders")
}

fn golden_files() -> BTreeSet<String> {
    let root = fixture_root().join("golden");
    let mut paths = BTreeSet::new();
    if !root.is_dir() {
        return paths;
    }
    for entry in walkdir::WalkDir::new(&root)
        .into_iter()
        .filter_map(Result::ok)
    {
        if entry.file_type().is_file() {
            let relative = entry
                .path()
                .strip_prefix(&root)
                .expect("walk stays under golden root");
            paths.insert(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    paths
}

fn first_diff(expected: &str, actual: &str) -> String {
    let expected_lines: Vec<&str> = expected.lines().collect();
    let actual_lines: Vec<&str> = actual.lines().collect();
    for (index, (expected_line, actual_line)) in
        expected_lines.iter().zip(actual_lines.iter()).enumerate()
    {
        if expected_line != actual_line {
            return format!(
                "first difference at line {}:\n  golden:   {expected_line}\n  rendered: {actual_line}",
                index + 1
            );
        }
    }
    format!(
        "line count differs: golden {} vs rendered {}",
        expected_lines.len(),
        actual_lines.len()
    )
}

#[test]
fn every_rendered_path_matches_its_golden() {
    let files = render_fixture();
    let golden_root = fixture_root().join("golden");

    if std::env::var_os("UPDATE_CONFORMANCE_GOLDENS").is_some() {
        if golden_root.is_dir() {
            fs::remove_dir_all(&golden_root).expect("clear stale goldens");
        }
        for (path, bytes) in &files {
            let destination = golden_root.join(path);
            fs::create_dir_all(destination.parent().expect("golden path has a parent"))
                .expect("create golden directory");
            fs::write(&destination, bytes).expect("write golden");
        }
        return;
    }

    let goldens = golden_files();
    let rendered: BTreeSet<String> = files.keys().cloned().collect();
    let missing: Vec<&String> = goldens.difference(&rendered).collect();
    let unexpected: Vec<&String> = rendered.difference(&goldens).collect();
    assert!(
        missing.is_empty(),
        "goldens exist but were not rendered: {missing:?}"
    );
    assert!(
        unexpected.is_empty(),
        "rendered paths have no golden: {unexpected:?}"
    );

    for (path, bytes) in &files {
        let golden = fs::read(golden_root.join(path)).expect("golden is readable");
        if golden != *bytes {
            let diff = first_diff(
                &String::from_utf8_lossy(&golden),
                &String::from_utf8_lossy(bytes),
            );
            panic!(
                "`{path}` drifted from its conformance fixture.\n{diff}\n\
                 Regenerate deliberately with UPDATE_CONFORMANCE_GOLDENS=1 and review the diff."
            );
        }
    }
}

#[test]
fn fixture_outputs_carry_expected_semantics() {
    let files = render_fixture();

    for required in [
        "AGENTS.md",
        "CLAUDE.md",
        ".claude/settings.json",
        ".claude/rules/scoped-rule.md",
        ".cursor/rules/scoped-rule.mdc",
        ".cursor/hooks.json",
        ".github/instructions/scoped-rule.instructions.md",
        ".github/hooks/base.json",
        ".github/prompts/delivery.prompt.md",
        ".codex/hooks.json",
        ".gemini/settings.json",
        ".agents/skills/pickup/SKILL.md",
        ".agents/skills/pickup/reference.md",
        ".agents/hooks.json",
    ] {
        assert!(
            files.contains_key(required),
            "fixture must render `{required}` for the seven-target matrix"
        );
    }

    let agents = String::from_utf8(files["AGENTS.md"].clone()).expect("AGENTS.md is UTF-8");
    assert!(
        agents.contains("DeepSeek Harness loads"),
        "the shared AGENTS.md must carry the DSH fallback paragraph"
    );
    assert!(
        agents.contains("plan-approval"),
        "the shared AGENTS.md must describe declared gates"
    );

    let claude = String::from_utf8(files["CLAUDE.md"].clone()).expect("CLAUDE.md is UTF-8");
    assert!(
        claude.contains("scoped-rule"),
        "scoped rules point at their file"
    );
    assert!(
        !claude.contains("Keep source changes small"),
        "native path scoping must omit the scoped body from always-on instructions"
    );
}
