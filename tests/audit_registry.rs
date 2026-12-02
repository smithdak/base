//! W-0082 regressions: registry traversal/lock trust, vendor atomicity, seal atomicity.

use std::fs;
use std::path::{Path, PathBuf};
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

fn sealed_pack(root: &Path, requires: &str) -> PathBuf {
    let pack = root.join("packs/demo/1.0.0");
    fs::create_dir_all(pack.join("knowledge")).unwrap();
    fs::write(
        pack.join("pack.md"),
        format!(
            "---\nschema: base.pack/v2\nid: demo\nversion: 1.0.0\ndescription: Demo.\nrequires-base: \"{requires}\"\ndependencies: []\n---\n\n# demo\n"
        ),
    )
    .unwrap();
    fs::write(pack.join("knowledge/one.md"), "# One\n").unwrap();
    base_cli::pack::seal_manifest(&pack).unwrap();
    pack
}

fn write_index(root: &Path, version: u64, path: &str, requires_base: &str, digest: &str) {
    let index = serde_json::json!({
        "schema": "base.registry/v1",
        "index_version": version,
        "updated_at": "2026-12-02T10:00:00Z",
        "packs": [{
            "id": "demo",
            "versions": [{
                "version": "1.0.0",
                "path": path,
                "digest": digest,
                "requires_base": requires_base,
            }]
        }]
    });
    fs::create_dir_all(root).unwrap();
    fs::write(
        root.join("index.json"),
        serde_json::to_string_pretty(&index).unwrap(),
    )
    .unwrap();
}

#[test]
fn index_paths_outside_the_expected_layout_are_rejected() {
    let source = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let pack = sealed_pack(source.path(), ">=2.0.0, <3.0.0");
    let digest = base_cli::pack::tree_checksum(&pack).unwrap();

    for path in [
        "../../outside/packs/demo/1.0.0",
        "C:/Windows/Temp/packs/demo/1.0.0",
        "/etc/packs/demo/1.0.0",
    ] {
        write_index(
            &source.path().join("index"),
            1,
            path,
            ">=2.0.0, <3.0.0",
            &digest,
        );
        let vendored = base(
            project.path(),
            home.path(),
            &[
                "registry",
                "index",
                "--from",
                source.path().join("index").to_str().unwrap(),
                "--json",
            ],
        );
        assert!(
            !vendored.status.success(),
            "path `{path}` must be rejected: {}",
            String::from_utf8_lossy(&vendored.stderr)
        );
        assert!(String::from_utf8_lossy(&vendored.stderr).contains("path"));
    }
}

#[test]
fn malformed_lock_fails_closed_and_vendor_does_not_destroy_a_good_index() {
    let source = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let pack = sealed_pack(source.path(), ">=2.0.0, <3.0.0");
    let digest = base_cli::pack::tree_checksum(&pack).unwrap();
    let index_dir = source.path().join("index");
    write_index(
        &index_dir,
        2,
        "packs/demo/1.0.0",
        ">=2.0.0, <3.0.0",
        &digest,
    );
    fs::create_dir_all(index_dir.join("packs/demo/1.0.0/knowledge")).unwrap();
    fs::write(
        index_dir.join("packs/demo/1.0.0/pack.md"),
        fs::read_to_string(pack.join("pack.md")).unwrap(),
    )
    .unwrap();
    fs::write(
        index_dir.join("packs/demo/1.0.0/knowledge/one.md"),
        "# One\n",
    )
    .unwrap();

    let vendored = base(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--from",
            index_dir.to_str().unwrap(),
            "--verify",
            "--json",
        ],
    );
    assert!(
        vendored.status.success(),
        "vendor failed: {}",
        String::from_utf8_lossy(&vendored.stderr)
    );
    let good = fs::read(project.path().join(".base/registry/index/index.json")).unwrap();

    // A malformed lock must not be treated as "no lock".
    fs::write(
        project.path().join(".base/registry/index.lock"),
        "<<<<<<< HEAD\n{\"index_version\": 9,",
    )
    .unwrap();
    let verify = base(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(!verify.status.success());
    assert!(String::from_utf8_lossy(&verify.stderr).contains("invalid index lock"));

    // An invalid source must not wipe the vendored index.
    let bad = source.path().join("bad");
    write_index(&bad, 0, "packs/demo/1.0.0", ">=2.0.0, <3.0.0", &digest);
    let failed = base(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--from",
            bad.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(!failed.status.success());
    assert_eq!(
        fs::read(project.path().join(".base/registry/index/index.json")).unwrap(),
        good,
        "a failed vendor destroyed the good index"
    );
}

#[test]
fn seal_failure_preserves_the_previous_checksum() {
    let root = TempDir::new().unwrap();
    let pack = sealed_pack(root.path(), ">=2.0.0, <3.0.0");
    let before = fs::read_to_string(pack.join("pack.md")).unwrap();
    assert!(before.contains("checksum: sha256:"));

    fs::create_dir_all(pack.join("tools")).unwrap();
    fs::write(pack.join("tools/x.txt"), "unsupported\n").unwrap();
    let sealed = Command::new(env!("CARGO_BIN_EXE_base"))
        .args(["pack", "seal", pack.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!sealed.status.success());

    let after = fs::read_to_string(pack.join("pack.md")).unwrap();
    assert_eq!(before, after, "a failed seal modified pack.md");
}

#[test]
fn the_pack_manifest_requires_base_is_enforced_by_verify() {
    let source = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let pack = sealed_pack(source.path(), ">=99.0.0, <100.0.0");
    let digest = base_cli::pack::tree_checksum(&pack).unwrap();
    let index_dir = source.path().join("index");
    write_index(
        &index_dir,
        1,
        "packs/demo/1.0.0",
        ">=2.0.0, <3.0.0",
        &digest,
    );
    fs::create_dir_all(index_dir.join("packs/demo/1.0.0/knowledge")).unwrap();
    fs::copy(
        pack.join("pack.md"),
        index_dir.join("packs/demo/1.0.0/pack.md"),
    )
    .unwrap();
    fs::copy(
        pack.join("knowledge/one.md"),
        index_dir.join("packs/demo/1.0.0/knowledge/one.md"),
    )
    .unwrap();

    let verified = base(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--from",
            index_dir.to_str().unwrap(),
            "--verify",
            "--json",
        ],
    );
    assert!(!verified.status.success());
    assert!(
        String::from_utf8_lossy(&verified.stderr).contains("manifest requires base"),
        "stderr: {}",
        String::from_utf8_lossy(&verified.stderr)
    );
}
