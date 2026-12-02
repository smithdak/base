use std::path::Path;

use anyhow::{Result, anyhow, bail};

use crate::cli::{FleetArgs, FleetCommand, FleetFormat};
use crate::fleet::cache::{DEFAULT_TTL_MINUTES, scan_incremental};
use crate::fleet::report::{build, load_snapshots, render_html, save_snapshot};
use crate::fleet::source::{FleetSource, GhSource, OfflineSource};

use super::print_json;

pub fn run(directory: &Path, args: FleetArgs, json: bool) -> Result<()> {
    match args.command {
        FleetCommand::Scan {
            org,
            offline,
            incremental,
        } => {
            let source: Box<dyn FleetSource> = match &offline {
                Some(path) => Box::new(OfflineSource::new(path)?),
                None => Box::new(GhSource::new(&org)),
            };
            let cache_path = directory.join(".base/fleet/cache.json");
            let snapshot = scan_incremental(
                source.as_ref(),
                &org,
                &cache_path,
                DEFAULT_TTL_MINUTES,
                incremental,
            )?;
            save_snapshot(directory, &snapshot)?;
            if json {
                return print_json(&snapshot);
            }
            println!(
                "Fleet scan — {} (source: {})",
                snapshot.org, snapshot.source
            );
            println!();
            println!("{:<32} {:<12} {:>7}  TARGETS", "REPO", "STATUS", "SCHEMA");
            for repo in &snapshot.repos {
                println!(
                    "{:<32} {:<12} {:>7}  {}",
                    repo.name,
                    repo.status,
                    repo.schema
                        .map_or_else(|| "-".to_owned(), |value| value.to_string()),
                    repo.targets.join(",")
                );
                if let Some(error) = &repo.error {
                    println!("  error: {error}");
                }
            }
            println!();
            println!(
                "summary: {} total, {} governed, {} legacy, {} unmanaged, {} errors",
                snapshot.summary.total,
                snapshot.summary.governed,
                snapshot.summary.legacy,
                snapshot.summary.unmanaged,
                snapshot.summary.errors
            );
            println!(
                "cache: {} hit(s), {} miss(es), {}",
                snapshot.cache.hits,
                snapshot.cache.misses,
                if snapshot.cache.written {
                    "written"
                } else {
                    "not written"
                }
            );
            Ok(())
        }
        FleetCommand::Report { format, out } => {
            let mut snapshots = load_snapshots(directory)?;
            let current = snapshots.pop().ok_or_else(|| {
                anyhow!(
                    "no fleet snapshots under .base/fleet/snapshots; run `base fleet scan` first"
                )
            })?;
            let previous = snapshots.pop();
            let report = build(current, previous);
            let rendered = match format {
                FleetFormat::Json => serde_json::to_string_pretty(&report)?,
                FleetFormat::Html => render_html(&report),
            };
            match out {
                Some(path) => {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&path, rendered)?;
                    eprintln!("wrote {}", path.display());
                }
                None => println!("{rendered}"),
            }
            Ok(())
        }
        FleetCommand::Remediate {
            apply,
            plan: _plan,
            max_prs,
            offline,
        } => {
            crate::fleet::remediate::require_offline(apply, offline.as_deref())?;
            let mut snapshots = load_snapshots(directory)?;
            let snapshot = snapshots.pop().ok_or_else(|| {
                anyhow!(
                    "no fleet snapshots under .base/fleet/snapshots; run `base fleet scan` first"
                )
            })?;
            let mut plan = crate::fleet::remediate::plan(&snapshot, apply, offline.as_deref());
            if apply {
                let root = offline.as_deref().expect("require_offline checked this");
                crate::fleet::remediate::apply(&mut plan, root, max_prs)?;
            }
            crate::fleet::remediate::write_receipt(directory, &mut plan)?;
            if json {
                return print_json(&plan);
            }
            println!(
                "Fleet remediation — {} ({} mode)",
                plan.org,
                if plan.apply { "apply" } else { "plan" }
            );
            println!();
            for finding in &plan.findings {
                println!(
                    "{:<32} {:<12} {:<12} {}",
                    finding.repo,
                    finding.status,
                    finding.action,
                    finding.command.as_deref().unwrap_or("-")
                );
            }
            if !plan.applied.is_empty() {
                println!();
                for outcome in &plan.applied {
                    println!(
                        "{:<32} {:<10} {}",
                        outcome.repo,
                        if outcome.success {
                            "applied"
                        } else {
                            "skipped"
                        },
                        outcome.detail
                    );
                }
            }
            if let Some(receipt) = &plan.receipt {
                println!();
                println!("receipt: {receipt}");
            }
            Ok(())
        }
        FleetCommand::Policy {
            check: _check,
            rollout,
            pack,
        } => {
            let (policy, digest) = crate::fleet::policy::load(directory)?;
            if let Some(id) = &pack
                && *id != policy.id
            {
                bail!(
                    "policy pack `{id}` not found; the policy file declares `{}`",
                    policy.id
                );
            }
            let mut snapshots = load_snapshots(directory)?;
            let snapshot = snapshots.pop().ok_or_else(|| {
                anyhow!(
                    "no fleet snapshots under .base/fleet/snapshots; run `base fleet scan` first"
                )
            })?;
            if rollout {
                let mut plan = crate::fleet::policy::rollout(&snapshot, &policy, &digest);
                crate::fleet::policy::write_receipt(directory, &mut plan)?;
                if json {
                    return print_json(&plan);
                }
                println!(
                    "Fleet policy rollout — {} {} ({})",
                    plan.policy.id, plan.policy.version, plan.policy.digest
                );
                for action in &plan.actions {
                    println!(
                        "{:<32} {:<18} {}",
                        action.repo, action.action, action.detail
                    );
                }
                if let Some(receipt) = &plan.receipt {
                    println!();
                    println!("receipt: {receipt}");
                }
                return Ok(());
            }
            let report = crate::fleet::policy::check(&snapshot, &policy, &digest);
            if json {
                return print_json(&report);
            }
            println!(
                "Fleet policy — {} {} ({})",
                report.policy.id, report.policy.version, report.policy.digest
            );
            println!();
            for repo in &report.repos {
                if repo.compliant {
                    println!("{:<32} compliant", repo.repo);
                } else {
                    println!("{:<32} NON-COMPLIANT", repo.repo);
                    for violation in &repo.violations {
                        println!("  - {violation}");
                    }
                }
            }
            println!();
            println!(
                "summary: {} total, {} compliant, {} non-compliant",
                report.summary.total, report.summary.compliant, report.summary.non_compliant
            );
            Ok(())
        }
    }
}
