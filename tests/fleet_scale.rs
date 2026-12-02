//! W-0065 scale: a 100-repository offline fleet with incremental reuse.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use tempfile::TempDir;

fn write_repo(root: &Path, name: &str, version: u32, lock: bool) {
    let base = root.join(name).join(".base");
    fs::create_dir_all(&base).unwrap();
    fs::write(
        base.join("base.toml"),
        format!("version = {version}\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n"),
    )
    .unwrap();
    if lock {
        fs::write(base.join("base.lock"), "version = 1\n").unwrap();
    }
}

#[test]
fn scans_one_hundred_repos_and_reuses_the_cache() {
    let fleet = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    for index in 0..80 {
        write_repo(fleet.path(), &format!("governed-{index:03}"), 3, true);
    }
    for index in 0..15 {
        write_repo(fleet.path(), &format!("legacy-{index:03}"), 2, false);
    }
    for index in 0..5 {
        fs::create_dir_all(fleet.path().join(format!("unmanaged-{index:03}"))).unwrap();
    }

    let run = |incremental: bool| {
        let mut args = vec![
            "fleet".to_owned(),
            "scan".to_owned(),
            "--org".to_owned(),
            "acme".to_owned(),
            "--offline".to_owned(),
            fleet.path().to_string_lossy().into_owned(),
            "--json".to_owned(),
        ];
        if incremental {
            args.push("--incremental".to_owned());
        }
        let output = Command::new(env!("CARGO_BIN_EXE_base"))
            .arg("--directory")
            .arg(fleet.path())
            .args(&args)
            .env("BASE_HOME", home.path())
            .env_remove("BASE_SESSION")
            .output()
            .expect("base binary runs");
        assert!(
            output.status.success(),
            "scan failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&output.stdout).expect("json")
    };

    let started = Instant::now();
    let cold = run(false);
    let cold_elapsed = started.elapsed();
    assert_eq!(cold["summary"]["total"], 100);
    assert_eq!(cold["summary"]["governed"], 80);
    assert_eq!(cold["summary"]["legacy"], 15);
    assert_eq!(cold["summary"]["unmanaged"], 5);
    assert_eq!(cold["summary"]["errors"], 0);
    assert_eq!(cold["cache"]["misses"], 100);

    let started = Instant::now();
    let warm = run(true);
    let warm_elapsed = started.elapsed();
    assert_eq!(warm["summary"]["total"], 100);
    assert_eq!(warm["cache"]["hits"], 100);
    assert_eq!(warm["cache"]["misses"], 0);
    assert_eq!(warm["cache"]["written"], true);

    println!(
        "100-repo scan: cold {cold_elapsed:?}, warm {warm_elapsed:?} (not a CI budget; see plan)"
    );
}
