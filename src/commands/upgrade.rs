use std::path::Path;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::cli::UpgradeArgs;
use crate::config::{CONFIG_SCHEMA_V3, Config, Lockfile, default_base_requirement};

use super::print_json;

#[derive(Debug, Serialize)]
struct UpgradeReport {
    from_version: u32,
    to_version: u32,
    previous_requires_base: Option<String>,
    new_requires_base: String,
    lockfile_path: String,
    packs_locked: usize,
    generated_locked: usize,
    already_upgraded: bool,
    dry_run: bool,
    changes: Vec<String>,
}

pub fn run(project_root: &Path, args: UpgradeArgs, json: bool) -> Result<()> {
    let mut config = Config::load_unchecked_version(project_root)?;
    let from_version = config.version;
    let previous_requires_base = config.requires_base.clone();
    let target_req = default_base_requirement();
    let lock_exists = Lockfile::path(project_root).is_file();

    let mut changes = Vec::new();
    if from_version != CONFIG_SCHEMA_V3 {
        changes.push(format!(
            "migrate `.base/base.toml` schema from version {from_version} to {CONFIG_SCHEMA_V3}"
        ));
    }
    let req_matches_v2 = previous_requires_base
        .as_deref()
        .and_then(|r| semver::VersionReq::parse(r).ok())
        .is_some_and(|req| {
            let runtime = semver::Version::parse(env!("CARGO_PKG_VERSION"))
                .expect("Cargo package version is valid semver");
            req.matches(&runtime)
        });
    if !req_matches_v2 {
        changes.push(format!(
            "update `requires-base` from `{}` to `{target_req}`",
            previous_requires_base.as_deref().unwrap_or("<unset>")
        ));
    }
    if !lock_exists || from_version != CONFIG_SCHEMA_V3 {
        changes.push(format!(
            "extract {} pack record(s) and {} generated hash(es) into `.base/base.lock`",
            config.packs.len(),
            config.generated.len()
        ));
    }

    let already_upgraded = changes.is_empty();
    let dry_run = args.dry_run || args.check;

    if !already_upgraded && !dry_run {
        config.version = CONFIG_SCHEMA_V3;
        if !req_matches_v2 {
            config.requires_base = Some(target_req.clone());
        }
        config.save(project_root)?;
    }

    let report = UpgradeReport {
        from_version,
        to_version: CONFIG_SCHEMA_V3,
        previous_requires_base,
        new_requires_base: if req_matches_v2 {
            config.requires_base.clone().unwrap_or(target_req)
        } else {
            target_req
        },
        lockfile_path: ".base/base.lock".to_owned(),
        packs_locked: config.packs.len(),
        generated_locked: config.generated.len(),
        already_upgraded,
        dry_run,
        changes,
    };

    if args.check && !report.already_upgraded {
        if json {
            print_json(&report)?;
        } else {
            println!("repository requires schema upgrade to v{CONFIG_SCHEMA_V3}:");
            for change in &report.changes {
                println!("  - {change}");
            }
        }
        bail!("repository schema is not upgraded to v{CONFIG_SCHEMA_V3}; run `base upgrade`");
    }

    if json {
        return print_json(&report);
    }

    if report.already_upgraded {
        println!("repository is already on schema v{CONFIG_SCHEMA_V3} (`.base/base.lock` present)");
    } else if report.dry_run {
        println!("upgrade preview (no files modified):");
        for change in &report.changes {
            println!("  - {change}");
        }
    } else {
        println!(
            "upgraded repository schema v{} -> v{} and wrote {}",
            report.from_version, report.to_version, report.lockfile_path
        );
        for change in &report.changes {
            println!("  - {change}");
        }
        println!(
            "next: run `base sync && base check` and commit `.base/base.toml` + `.base/base.lock`"
        );
    }
    Ok(())
}
