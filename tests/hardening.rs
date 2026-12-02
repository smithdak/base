//! W-0087 regressions: registry reparse guards and pack `requires-base` enforcement.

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

fn init(project: &Path, home: &Path) {
    assert!(base(project, home, &["init", "--project"]).status.success());
}

fn sealed_future_pack(root: &Path) -> PathBuf {
    let pack = root.join("future-pack");
    fs::create_dir_all(pack.join("knowledge")).unwrap();
    fs::write(
        pack.join("pack.md"),
        "---\nschema: base.pack/v2\nid: future-pack\nversion: 1.0.0\ndescription: Needs a newer Base.\nrequires-base: \">=99.0.0, <100.0.0\"\ndependencies: []\n---\n\n# future\n",
    )
    .unwrap();
    fs::write(pack.join("knowledge/one.md"), "# One\n").unwrap();
    base_cli::pack::seal_manifest(&pack).unwrap();
    pack
}

#[test]
fn pack_requiring_newer_base_is_rejected_by_check_and_adopt() {
    let root = TempDir::new().unwrap();
    let pack = sealed_future_pack(root.path());
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    init(project.path(), home.path());

    let checked = base(
        project.path(),
        home.path(),
        &["pack", "check", pack.to_str().unwrap(), "--json"],
    );
    assert!(!checked.status.success());
    assert!(
        String::from_utf8_lossy(&checked.stderr).contains("requires Base"),
        "stderr: {}",
        String::from_utf8_lossy(&checked.stderr)
    );

    let adopted = base(
        project.path(),
        home.path(),
        &[
            "adopt",
            "future-pack",
            "--from",
            root.path().to_str().unwrap(),
        ],
    );
    assert!(!adopted.status.success());
    assert!(
        String::from_utf8_lossy(&adopted.stderr).contains("requires Base"),
        "stderr: {}",
        String::from_utf8_lossy(&adopted.stderr)
    );
}

#[cfg(windows)]
fn make_junction(link: &Path, target: &Path) -> bool {
    Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
fn make_junction(link: &Path, target: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[test]
fn registry_control_plane_reparse_is_rejected() {
    let project = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    init(project.path(), home.path());
    let outside = TempDir::new().unwrap();
    let link = project.path().join(".base/registry");
    if !make_junction(&link, outside.path()) {
        return; // the OS refused; nothing to assert
    }

    let source = TempDir::new().unwrap();
    fs::write(
        source.path().join("index.json"),
        r#"{"schema":"base.registry/v1","index_version":1,"updated_at":"2026-12-02T00:00:00Z","packs":[]}"#,
    )
    .unwrap();

    let vendored = base(
        project.path(),
        home.path(),
        &[
            "registry",
            "index",
            "--from",
            source.path().to_str().unwrap(),
            "--json",
        ],
    );
    assert!(!vendored.status.success());
    assert!(
        String::from_utf8_lossy(&vendored.stderr).contains("symlink/reparse"),
        "stderr: {}",
        String::from_utf8_lossy(&vendored.stderr)
    );

    let verified = base(
        project.path(),
        home.path(),
        &["registry", "index", "--verify", "--json"],
    );
    assert!(!verified.status.success());
    assert!(String::from_utf8_lossy(&verified.stderr).contains("symlink/reparse"));
}
