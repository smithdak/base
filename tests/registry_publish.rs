//! W-0072 integration: publish signs the exact index bytes; verify proves authorship.

use std::fs;
use std::path::{Path, PathBuf};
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

fn sealed_pack(root: &Path, id: &str) -> PathBuf {
    let pack = root.join(id);
    fs::create_dir_all(pack.join("knowledge")).unwrap();
    fs::write(
        pack.join("pack.md"),
        format!(
            "---\nschema: base.pack/v2\nid: {id}\nversion: 1.0.0\ndescription: A demo pack.\nrequires-base: \">=3.0.0, <4.0.0\"\ndependencies: []\n---\n\n# {id}\n"
        ),
    )
    .unwrap();
    fs::write(pack.join("knowledge/one.md"), "# One\n").unwrap();
    base_cli::pack::seal_manifest(&pack).unwrap();
    pack
}

fn keypair(home: &Path, dir: &Path) -> (PathBuf, PathBuf) {
    let secret = dir.join("signing.key");
    let output = run(
        dir,
        home,
        &["keygen", "--out", secret.to_str().unwrap(), "--json"],
    );
    assert!(
        output.status.success(),
        "keygen failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    (
        PathBuf::from(report["secret_file"].as_str().unwrap()),
        PathBuf::from(report["public_file"].as_str().unwrap()),
    )
}

#[test]
fn publish_then_verify_with_the_public_key() {
    let pack = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let pack_root = sealed_pack(pack.path(), "demo");
    let (secret, public) = keypair(home.path(), pack.path());

    let published = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "publish",
            "--pack",
            pack_root.to_str().unwrap(),
            "--key-file",
            secret.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(
        published.status.success(),
        "publish failed: {}",
        String::from_utf8_lossy(&published.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&published.stdout).expect("json");
    assert_eq!(report["index_version"], 1);
    assert_eq!(report["dry_run"], false);
    assert!(report["key_id"].as_str().unwrap().starts_with("ed25519:"));

    let index_dir = project.path().join(".base/registry/index");
    assert!(index_dir.join("index.json").is_file());
    assert!(index_dir.join("index.json.dsse").is_file());
    assert!(
        index_dir
            .join("packs/demo/1.0.0/knowledge/one.md")
            .is_file(),
        "the pack is vendored into the index"
    );

    let verified = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--verify",
            "--public-key",
            public.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(
        verified.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verified.stderr)
    );
    let verified: serde_json::Value = serde_json::from_slice(&verified.stdout).expect("json");
    assert_eq!(verified["verify"]["signature"]["status"], "verified");
}

#[test]
fn tampering_with_the_signed_index_fails_coverage() {
    let pack = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let pack_root = sealed_pack(pack.path(), "demo");
    let (secret, public) = keypair(home.path(), pack.path());

    assert!(
        run(
            project.path(),
            home.path(),
            &[
                "registry",
                "publish",
                "--pack",
                pack_root.to_str().unwrap(),
                "--key-file",
                secret.to_str().unwrap(),
                "--json",
            ],
        )
        .status
        .success()
    );

    let index = project.path().join(".base/registry/index/index.json");
    let mut bytes = fs::read(&index).unwrap();
    bytes.push(b' ');
    fs::write(&index, bytes).unwrap();

    let verified = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--verify",
            "--public-key",
            public.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(!verified.status.success());
    assert!(String::from_utf8_lossy(&verified.stderr).contains("does not cover"));
}

#[test]
fn dry_run_writes_nothing_and_unsealed_packs_are_rejected() {
    let pack = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let pack_root = sealed_pack(pack.path(), "demo");
    let (secret, _public) = keypair(home.path(), pack.path());

    let first = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "publish",
            "--pack",
            pack_root.to_str().unwrap(),
            "--key-file",
            secret.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(first.status.success());
    let index = project.path().join(".base/registry/index/index.json");
    let before = fs::read(&index).unwrap();

    let dry = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "publish",
            "--pack",
            pack_root.to_str().unwrap(),
            "--key-file",
            secret.to_str().unwrap(),
            "--dry-run",
            "--json",
        ],
    );
    assert!(dry.status.success());
    let report: serde_json::Value = serde_json::from_slice(&dry.stdout).expect("json");
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["index_version"], 2);
    assert_eq!(fs::read(&index).unwrap(), before, "dry run must not write");

    // A v2 pack without a checksum is rejected before any write.
    let unsealed = pack.path().join("unsealed");
    fs::create_dir_all(unsealed.join("knowledge")).unwrap();
    fs::write(
        unsealed.join("pack.md"),
        "---\nschema: base.pack/v2\nid: unsealed\nversion: 1.0.0\ndescription: Unsealed.\n---\n",
    )
    .unwrap();
    let rejected = run(
        project.path(),
        home.path(),
        &[
            "registry",
            "publish",
            "--pack",
            unsealed.to_str().unwrap(),
            "--key-file",
            secret.to_str().unwrap(),
            "--json",
        ],
    );
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("seal"));
}
