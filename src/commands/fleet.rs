use std::path::Path;

use anyhow::Result;

use crate::cli::{FleetArgs, FleetCommand};
use crate::fleet::scan::scan;
use crate::fleet::source::{FleetSource, GhSource, OfflineSource};

use super::print_json;

pub fn run(directory: &Path, args: FleetArgs, json: bool) -> Result<()> {
    match args.command {
        FleetCommand::Scan { org, offline } => {
            let source: Box<dyn FleetSource> = match &offline {
                Some(path) => Box::new(OfflineSource::new(path)?),
                None => Box::new(GhSource::new(&org)),
            };
            let snapshot = scan(source.as_ref(), &org)?;
            if json {
                return print_json(&snapshot);
            }
            let _ = directory;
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
            Ok(())
        }
    }
}
