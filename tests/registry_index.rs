//! W-0071 integration: vendor, offline verify, tamper, rollback, compatibility.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn run(project: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_base"))
        .arg("--directory")
        .arg(project)
        .args(args)
        .env("BASE_HOME", home)
        .env_remove("BASE_SESSION")
        .output()
        .expect("base binary runs")
}

fn sealed_pack(root: &Path) {
    let pack = root.join("packs/demo/1.0.0");
    fs::create_dir_all(pack.join("knowledge")).unwrap();
    fs::write(
        pack.join("pack.md"),
        "---\nschema: base.pack/v2\nid: demo\nversion: 1.0.0\ndescription: A demo pack.\nrequires-base: \">=3.0.0, <4.0.0\"\ndependencies: []\n---\n\n# demo\n",
    )
    .unwrap();
    fs::write(pack.join("knowledge/one.md"), "# One\n").unwrap();
    base_cli::pack::seal_manifest(&pack).unwrap();
}

fn write_index(root: &Path, version: u64, requires_base: &str, updated_at: &str) {
    let digest = base_cli::pack::tree_checksum(&root.join("packs/demo/1.0.0")).unwrap();
    let index = serde_json::json!({
        "schema": "base.registry/v1",
        "index_version": version,
        "updated_at": updated_at,
        "packs": [{
            "id": "demo",
            "versions": [{
                "version": "1.0.0",
                "path": "packs/demo/1.0.0",
                "digest": digest,
                "requires_base": requires_base,
            }]
        }]
    });
    fs::write(
        root.join("index.json"),
        serde_json::to_string_pretty(&index).unwrap(),
    )
    .unwrap();
}

fn fixture() -> (TempDir, TempDir) {
    let source = TempDir::new().unwrap();
    sealed_pack(source.path());
    write_index(source.path(), 1, ">=3.0.0, <4.0.0", "2026-12-02T10:00:00Z");
    (source, TempDir::new().unwrap())
}

fn source_arg(source: &Path) -> String {
    source.to_string_lossy().into_owned()
}

#[test]
fn vendor_then_verify_offline_and_detect_tampering() {
    let (source, project) = fixture();
    let home = TempDir::new().unwrap();

    let vendored = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--from",
            &source_arg(source.path()),
            "--json",
        ],
    );
    assert!(
        vendored.status.success(),
        "vendor failed: {}",
        String::from_utf8_lossy(&vendored.stderr)
    );
    let vendored: serde_json::Value = serde_json::from_slice(&vendored.stdout).expect("json");
    assert_eq!(vendored["vendor"]["packs"], 1);

    let verified = run(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(
        verified.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verified.stderr)
    );
    let verified: serde_json::Value = serde_json::from_slice(&verified.stdout).expect("json");
    assert_eq!(verified["verify"]["index_version"], 1);
    assert_eq!(verified["verify"]["versions"], 1);
    assert_eq!(verified["verify"]["signature"]["status"], "unsigned");
    assert!(project.path().join(".base/registry/index.lock").is_file());

    // Same index, same bytes: idempotent.
    let again = run(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(again.status.success(), "idempotent verify must pass");

    // Tamper with the vendored pack.
    let tampered = project
        .path()
        .join(".base/registry/index/packs/demo/1.0.0/knowledge/one.md");
    fs::write(&tampered, "# changed\n").unwrap();
    let failed = run(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("digest mismatch"));
}

#[test]
fn rollback_and_same_version_mutation_are_rejected() {
    let (source, project) = fixture();
    let home = TempDir::new().unwrap();
    assert!(
        run(
            project.path(),
            home.path(),
            &[
                "registry",
                "index",
                "--from",
                &source_arg(source.path()),
                "--verify",
                "--json",
            ],
        )
        .status
        .success()
    );

    // Same version, different bytes.
    write_index(source.path(), 1, ">=3.0.0, <4.0.0", "2026-12-03T10:00:00Z");
    assert!(
        run(
            project.path(),
            home.path(),
            &[
                "registry",
                "index",
                "--from",
                &source_arg(source.path()),
                "--json",
            ],
        )
        .status
        .success()
    );
    let mutated = run(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(!mutated.status.success());
    assert!(String::from_utf8_lossy(&mutated.stderr).contains("different bytes"));

    // A lock ahead of the index is a rollback.
    let lock_path = project.path().join(".base/registry/index.lock");
    let lock = fs::read_to_string(&lock_path).unwrap();
    let mut lock: serde_json::Value = serde_json::from_str(&lock).unwrap();
    lock["index_version"] = serde_json::json!(9);
    fs::write(&lock_path, serde_json::to_string_pretty(&lock).unwrap()).unwrap();
    let rolled = run(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(!rolled.status.success());
    assert!(String::from_utf8_lossy(&rolled.stderr).contains("rollback rejected"));
}

#[test]
fn incompatible_requires_base_is_rejected() {
    let (source, project) = fixture();
    let home = TempDir::new().unwrap();
    write_index(source.path(), 1, ">=9.0.0, <10.0.0", "2026-12-02T10:00:00Z");
    assert!(
        run(
            project.path(),
            home.path(),
            &[
                "registry",
                "index",
                "--from",
                &source_arg(source.path()),
                "--json",
            ],
        )
        .status
        .success()
    );
    let failed = run(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("requires base"));
}
