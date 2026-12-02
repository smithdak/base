//! Run receipt and supervisor lifecycle (W-0075).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::run::descriptor;
use crate::run::protocol::{self, RunContext, RunnerOutcome};

pub const SCHEMA: &str = "base.run/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunReceipt {
    pub schema: String,
    pub run: String,
    pub work_item: String,
    pub runner: String,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    pub outcome: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub events: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub fn find_work_item(root: &Path, id: &str) -> Result<PathBuf> {
    let work = root.join(".base/work");
    let prefix = format!("{id}-");
    let mut found = None;
    for entry in fs::read_dir(&work).with_context(|| format!("cannot read {}", work.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if (name == id || name.starts_with(&prefix)) && entry.path().join("item.md").is_file() {
            found = Some(entry.path());
            break;
        }
    }
    found.with_context(|| format!("work item `{id}` not found under .base/work"))
}

fn slug_for(work_item: &str) -> String {
    format!(
        "{}-{}",
        chrono::Utc::now().format("%Y-%m-%d"),
        work_item.to_lowercase()
    )
}

pub fn start(
    root: &Path,
    work_item: &str,
    runner_name: &str,
    budget_usd: Option<f64>,
    dry_run: bool,
) -> Result<RunReceipt> {
    find_work_item(root, work_item)?;
    let descriptor = descriptor::load(root, runner_name)?;
    let Some(budget) = budget_usd else {
        bail!("--budget <usd> is required; a run cannot start without a cap");
    };
    if budget <= 0.0 {
        bail!("--budget must be positive");
    }

    let run = slug_for(work_item);
    let run_dir = root.join(".base/runs").join(&run);
    if run_dir.exists() {
        bail!(
            "run `{run}` already exists at {}; choose another work item or clear it",
            run_dir.display()
        );
    }
    let started_at = now();
    let base_receipt = RunReceipt {
        schema: SCHEMA.to_owned(),
        run: run.clone(),
        work_item: work_item.to_owned(),
        runner: runner_name.to_owned(),
        started_at: started_at.clone(),
        finished_at: None,
        outcome: if dry_run { "planned" } else { "running" }.to_owned(),
        exit_code: None,
        events: 0,
        budget_usd: Some(budget),
        dry_run,
        reason: None,
    };
    if dry_run {
        return Ok(base_receipt);
    }

    fs::create_dir_all(&run_dir).with_context(|| format!("cannot create {}", run_dir.display()))?;
    write_receipt(&run_dir, &base_receipt)?;

    let context = RunContext {
        repo: root.to_path_buf(),
        run_id: run.clone(),
        run_dir: run_dir.clone(),
        work_item: work_item.to_owned(),
        session: None,
        budget_usd: Some(format!("{budget}")),
    };
    let mut command = protocol::child_command(&descriptor, &context)?;
    let output = command
        .output()
        .with_context(|| format!("cannot spawn runner `{runner_name}`"))?;

    let mut events = 0usize;
    let mut parse_error = None;
    let event_file = descriptor
        .event_file
        .as_deref()
        .map(|template| protocol::substitute(template, &context, None))
        .transpose()?;
    if let Some(path) = event_file.filter(|path| Path::new(path).is_file()) {
        match protocol::read_events(Path::new(&path)) {
            Ok(parsed) => events = parsed.len(),
            Err(error) => parse_error = Some(error.to_string()),
        }
    } else {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if line.trim().is_empty() {
                continue;
            }
            match protocol::parse_event_line(line) {
                Ok(_) => events += 1,
                Err(error) => {
                    parse_error = Some(error.to_string());
                    break;
                }
            }
        }
    }

    let (outcome, reason) = if let Some(error) = parse_error {
        ("failure".to_owned(), Some(error))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let reason = (!output.status.success() && !stderr.is_empty()).then_some(stderr);
        (
            outcome_label(protocol::map_exit(output.status.code())),
            reason,
        )
    };
    let receipt = RunReceipt {
        schema: SCHEMA.to_owned(),
        run: run.clone(),
        work_item: work_item.to_owned(),
        runner: runner_name.to_owned(),
        started_at,
        finished_at: Some(now()),
        outcome,
        exit_code: output.status.code(),
        events,
        budget_usd: Some(budget),
        dry_run: false,
        reason,
    };
    write_receipt(&run_dir, &receipt)?;
    Ok(receipt)
}

fn outcome_label(outcome: RunnerOutcome) -> String {
    match outcome {
        RunnerOutcome::Completed => "completed",
        RunnerOutcome::PolicyDenied => "policy-denied",
        RunnerOutcome::BudgetExceeded => "budget-exceeded",
        RunnerOutcome::Failure => "failure",
        RunnerOutcome::Timeout => "timeout",
        RunnerOutcome::Other(code) => return format!("other:{code}"),
    }
    .to_owned()
}

pub fn status(root: &Path, run: Option<&str>) -> Result<RunReceipt> {
    match run {
        Some(run) => read_receipt(&root.join(".base/runs").join(run)),
        None => {
            let runs = root.join(".base/runs");
            let mut best: Option<RunReceipt> = None;
            if runs.is_dir() {
                for entry in fs::read_dir(&runs)
                    .with_context(|| format!("cannot read {}", runs.display()))?
                {
                    let entry = entry?;
                    if !entry.path().is_dir() {
                        continue;
                    }
                    let Ok(receipt) = read_receipt(&entry.path()) else {
                        continue;
                    };
                    if best
                        .as_ref()
                        .is_none_or(|current| receipt.started_at > current.started_at)
                    {
                        best = Some(receipt);
                    }
                }
            }
            best.context("no runs found under .base/runs; start one with `base run start`")
        }
    }
}

pub fn abort(root: &Path, run: &str, reason: Option<&str>) -> Result<RunReceipt> {
    let run_dir = root.join(".base/runs").join(run);
    let mut receipt = read_receipt(&run_dir)?;
    if receipt.finished_at.is_some() {
        bail!(
            "run `{run}` already finished with outcome `{}`; only an incomplete run can be aborted",
            receipt.outcome
        );
    }
    receipt.outcome = "aborted".to_owned();
    receipt.finished_at = Some(now());
    receipt.reason = reason.map(str::to_owned);
    write_receipt(&run_dir, &receipt)?;
    Ok(receipt)
}

fn read_receipt(run_dir: &Path) -> Result<RunReceipt> {
    let path = run_dir.join("run.json");
    let text = fs::read_to_string(&path)
        .with_context(|| format!("cannot read run receipt {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("invalid run receipt {}", path.display()))
}

fn write_receipt(run_dir: &Path, receipt: &RunReceipt) -> Result<()> {
    let path = run_dir.join("run.json");
    let text = serde_json::to_string_pretty(receipt).context("cannot encode run receipt")?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

fn now() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}
