use std::path::Path;

use anyhow::{Result, bail};

use crate::cli::{RunArgs, RunCommand};
use crate::run::supervisor::{self, RunReceipt};

use super::print_json;

pub fn run(root: &Path, args: RunArgs, json: bool) -> Result<()> {
    match args.command {
        RunCommand::Start {
            work_item,
            runner,
            budget,
            max_tokens,
            max_wall_minutes,
            risk_path,
            allow_high_risk,
            dry_run,
        } => {
            let config = crate::config::Config::load(root)?;
            let runner = match runner.or_else(|| {
                config
                    .run
                    .as_ref()
                    .and_then(|run| run.default_runner.clone())
            }) {
                Some(runner) => runner,
                None => bail!("no runner: pass --runner or set `[run].default-runner`"),
            };
            let configured = config.budget.as_ref();
            let usd = narrow_f64(budget, configured.and_then(|budget| budget.max_usd));
            let max_tokens =
                narrow_u64(max_tokens, configured.and_then(|budget| budget.max_tokens));
            let max_wall_minutes = narrow_u64(
                max_wall_minutes,
                configured.and_then(|budget| budget.max_wall_minutes),
            );
            let Some(usd) = usd else {
                bail!(
                    "a budget cap is required: pass --budget or set `[budget].max-usd` in `.base/base.toml`"
                );
            };
            let caps = supervisor::Caps {
                usd,
                max_tokens,
                max_wall_minutes,
            };
            let risk = supervisor::RiskInput {
                paths: risk_path,
                allow_high: allow_high_risk,
            };
            let receipt = supervisor::start(root, &work_item, &runner, caps, risk, dry_run)?;
            let failed = !dry_run && receipt.outcome != "completed";
            if json {
                print_json(&receipt)?;
            } else {
                print_receipt(&receipt);
            }
            if failed {
                bail!(
                    "run `{}` finished with outcome `{}`{}",
                    receipt.run,
                    receipt.outcome,
                    receipt
                        .reason
                        .as_deref()
                        .map(|reason| format!(": {reason}"))
                        .unwrap_or_default()
                );
            }
            Ok(())
        }
        RunCommand::Status { run } => {
            let receipt = supervisor::status(root, run.as_deref())?;
            if json {
                print_json(&receipt)
            } else {
                print_receipt(&receipt);
                Ok(())
            }
        }
        RunCommand::Abort { run, reason } => {
            let receipt = supervisor::abort(root, &run, reason.as_deref())?;
            if json {
                print_json(&receipt)
            } else {
                print_receipt(&receipt);
                Ok(())
            }
        }
        RunCommand::Resume {
            run,
            budget,
            max_tokens,
            max_wall_minutes,
            runner,
        } => {
            let Some(usd) = budget else {
                bail!("--budget <usd> is required; a resumed run cannot start without a cap");
            };
            let caps = supervisor::Caps {
                usd,
                max_tokens,
                max_wall_minutes,
            };
            let receipt = supervisor::resume(root, &run, caps, runner.as_deref())?;
            let failed = receipt.outcome != "completed";
            if json {
                print_json(&receipt)?;
            } else {
                print_receipt(&receipt);
            }
            if failed {
                bail!(
                    "run `{}` finished with outcome `{}`{}",
                    receipt.run,
                    receipt.outcome,
                    receipt
                        .reason
                        .as_deref()
                        .map(|reason| format!(": {reason}"))
                        .unwrap_or_default()
                );
            }
            Ok(())
        }
    }
}

fn narrow_f64(flag: Option<f64>, configured: Option<f64>) -> Option<f64> {
    match (flag, configured) {
        (Some(flag), Some(configured)) => Some(flag.min(configured)),
        (flag, configured) => flag.or(configured),
    }
}

fn narrow_u64(flag: Option<u64>, configured: Option<u64>) -> Option<u64> {
    match (flag, configured) {
        (Some(flag), Some(configured)) => Some(flag.min(configured)),
        (flag, configured) => flag.or(configured),
    }
}

fn print_receipt(receipt: &RunReceipt) {
    println!(
        "run {} — {} ({}, {} event(s){})",
        receipt.run,
        receipt.outcome,
        receipt.runner,
        receipt.events,
        receipt
            .exit_code
            .map(|code| format!(", exit {code}"))
            .unwrap_or_default()
    );
    println!(
        "  work item: {} | budget: {} | risk: {} | started: {}",
        receipt.work_item,
        receipt
            .budget_usd
            .map(|budget| format!("${budget}"))
            .unwrap_or_else(|| "none".to_owned()),
        receipt.risk_tier,
        receipt.started_at
    );
    if let Some(finished) = &receipt.finished_at {
        println!("  finished: {finished}");
    }
    if let Some(reason) = &receipt.reason {
        println!("  reason: {reason}");
    }
}
