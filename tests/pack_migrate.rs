//! W-0073 integration: v1 packs upgrade to v2 without losing capabilities or body.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;
use walkdir::WalkDir;

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

fn v1_pack(root: &Path) -> PathBuf {
    let pack = root.join("legacy-pack");
    fs::create_dir_all(pack.join("knowledge")).unwrap();
    fs::write(
        pack.join("pack.md"),
        "---\nid: legacy-pack\nversion: 1.0.0\ndescription: A legacy pack.\ncapabilities:\n  hooks: false\n  verifiers: false\n  commands: []\n  network: false\n---\n\n# legacy\n\nBody must survive the upgrade.\n",
    )
    .unwrap();
    fs::write(pack.join("knowledge/one.md"), "# One\n").unwrap();
    pack
}

#[test]
fn v1_upgrade_is_idempotent_and_preserves_capabilities() {
    let home = TempDir::new().unwrap();
    let root = TempDir::new().unwrap();
    let pack = v1_pack(root.path());

    let upgraded = run(
        home.path(),
        &["pack", "seal", pack.to_str().unwrap(), "--to-v2", "--json"],
    );
    assert!(
        upgraded.status.success(),
        "upgrade failed: {}",
        String::from_utf8_lossy(&upgraded.stderr)
    );

    let first = fs::read_to_string(pack.join("pack.md")).unwrap();
    for expected in [
        "schema: base.pack/v2",
        "requires-base: \">=3.0.0, <4.0.0\"",
        "dependencies: []",
        "hooks: false",
        "Body must survive the upgrade.",
        "checksum: sha256:",
    ] {
        assert!(
            first.contains(expected),
            "migrated manifest is missing `{expected}`:\n{first}"
        );
    }

    let checked = run(
        home.path(),
        &["pack", "check", pack.to_str().unwrap(), "--json"],
    );
    assert!(
        checked.status.success(),
        "check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );

    let again = run(
        home.path(),
        &["pack", "seal", pack.to_str().unwrap(), "--to-v2", "--json"],
    );
    assert!(again.status.success());
    let second = fs::read_to_string(pack.join("pack.md")).unwrap();
    assert_eq!(
        first, second,
        "re-running the upgrade must be byte-identical"
    );
}

#[test]
fn bundled_pack_is_v2_and_checks() {
    let home = TempDir::new().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/packs/software-delivery");
    let manifest = fs::read_to_string(path.join("pack.md")).unwrap();
    assert!(manifest.contains("schema: base.pack/v2"));
    assert!(manifest.contains("checksum: sha256:"));

    let checked = run(
        home.path(),
        &["pack", "check", path.to_str().unwrap(), "--json"],
    );
    assert!(
        checked.status.success(),
        "bundled pack check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).expect("json");
    assert_eq!(report["schema"], "base.pack/v2");
    assert_eq!(report["requires_base"], ">=3.0.0, <4.0.0");
}

fn project_run(project: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(project)
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in WalkDir::new(from) {
        let entry = entry.unwrap();
        let relative = entry.path().strip_prefix(from).unwrap();
        let destination = to.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&destination).unwrap();
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
}

#[test]
fn same_version_v1_to_v2_migration_requires_force() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    assert!(
        project_run(project.path(), home.path(), &["init", "--project"])
            .status
            .success()
    );

    let source = TempDir::new().unwrap();
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join(".base/packs/software-delivery"),
        &source.path().join("software-delivery"),
    );

    let adopted = project_run(
        project.path(),
        home.path(),
        &[
            "adopt",
            "software-delivery",
            "--from",
            source.path().to_str().unwrap(),
            "--json",
        ],
    );
    assert!(
        adopted.status.success(),
        "initial adopt failed: {}",
        String::from_utf8_lossy(&adopted.stderr)
    );

    base_cli::pack::upgrade_manifest_v2(&source.path().join("software-delivery")).unwrap();

    let refused = project_run(
        project.path(),
        home.path(),
        &[
            "adopt",
            "software-delivery",
            "--upgrade",
            "--from",
            source.path().to_str().unwrap(),
        ],
    );
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("versions are immutable"));

    let forced = project_run(
        project.path(),
        home.path(),
        &[
            "adopt",
            "software-delivery",
            "--upgrade",
            "--from",
            source.path().to_str().unwrap(),
            "--force",
            "--json",
        ],
    );
    assert!(
        forced.status.success(),
        "forced migration failed: {}",
        String::from_utf8_lossy(&forced.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&forced.stdout).expect("json");
    assert_eq!(report["action"], "reinstalled");
    assert_eq!(report["version"], "1.2.0");

    let manifest =
        fs::read_to_string(project.path().join(".base/packs/software-delivery/pack.md")).unwrap();
    assert!(manifest.contains("schema: base.pack/v2"));

    let checked = project_run(
        project.path(),
        home.path(),
        &[
            "pack",
            "check",
            project
                .path()
                .join(".base/packs/software-delivery")
                .to_str()
                .unwrap(),
            "--json",
        ],
    );
    assert!(
        checked.status.success(),
        "migrated pack check failed: {}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let check: serde_json::Value = serde_json::from_slice(&checked.stdout).expect("json");
    assert_eq!(check["schema"], "base.pack/v2");
}
