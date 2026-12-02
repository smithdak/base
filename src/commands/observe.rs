use std::path::Path;

use anyhow::Result;

use crate::cli::{ObserveArgs, ObserveCommand};

use super::print_json;

pub fn run(project_root: &Path, args: ObserveArgs, json: bool) -> Result<()> {
    match args.command {
        ObserveCommand::Ingest { since } => {
            let config = crate::config::Config::load(project_root)?;
            let report = crate::observe::store::ingest(
                project_root,
                &config.security.deny_read_paths,
                since.as_deref(),
            )?;
            if json {
                return print_json(&report);
            }
            println!(
                "observe ingest: {} file(s), {} committed, {} duplicate(s), {} dropped, {} malformed, {} rejected",
                report.files,
                report.committed,
                report.duplicates,
                report.dropped,
                report.malformed,
                report.rejected
            );
            Ok(())
        }
    }
}
