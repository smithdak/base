//! Run receipt and streaming supervisor (W-0075, W-0076, W-0078).

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::run::descriptor::{self, EventSource, RunnerDescriptor};
use crate::run::protocol::{self, RunContext, RunnerOutcome};

pub const SCHEMA: &str = "base.run/v1";

#[derive(Debug, Clone, Copy)]
pub struct Caps {
    pub usd: f64,
    pub max_tokens: Option<u64>,
    pub max_wall_minutes: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct RiskInput {
    pub paths: Vec<String>,
    pub allow_high: bool,
}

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
    #[serde(default)]
    pub spent_usd: f64,
    #[serde(default)]
    pub tokens_in: u64,
    #[serde(default)]
    pub tokens_out: u64,
    #[serde(default)]
    pub budget_exceeded: bool,
    #[serde(default)]
    pub cost_incomplete: bool,
    #[serde(default = "default_tier")]
    pub risk_tier: String,
    #[serde(default)]
    pub risk_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_policy_sha256: Option<String>,
    #[serde(default)]
    pub resumed: bool,
}

fn default_tier() -> String {
    "medium".to_owned()
}

#[derive(Debug, Default)]
struct Meter {
    events: usize,
    spent: f64,
    tokens_in: u64,
    tokens_out: u64,
    cost_incomplete: bool,
    seen: HashSet<String>,
}

impl Meter {
    fn ingest(&mut self, line: &str) -> Result<(), String> {
        let event = protocol::parse_event_line(line).map_err(|error| error.to_string())?;
        let key = if event.id.is_empty() {
            crate::integrity::digest(line.as_bytes())
        } else {
            event.id.clone()
        };
        if !self.seen.insert(key) {
            return Ok(());
        }
        self.events += 1;
        if event.kind != "cost.tick" {
            return Ok(());
        }
        if let Some(value) = event
            .attrs
            .get("tokens_in")
            .and_then(serde_json::Value::as_u64)
        {
            self.tokens_in = self.tokens_in.saturating_add(value);
        }
        if let Some(value) = event
            .attrs
            .get("tokens_out")
            .and_then(serde_json::Value::as_u64)
        {
            self.tokens_out = self.tokens_out.saturating_add(value);
        }
        match event.attrs.get("usd") {
            Some(value) => {
                match value
                    .as_f64()
                    .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
                {
                    Some(usd) if usd.is_finite() && usd >= 0.0 => self.spent += usd,
                    Some(_) => {
                        return Err("cost.tick usd must be finite and non-negative".to_owned());
                    }
                    None => self.cost_incomplete = true,
                }
            }
            None => self.cost_incomplete = true,
        }
        Ok(())
    }
}

/// Terminate the runner and its descendants. The direct child alone is not enough: a shell-out
/// runner leaves grandchildren spending after the cap breach.
pub fn kill_pid_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        use std::collections::HashMap;
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        if let Ok(output) = std::process::Command::new("ps")
            .args(["-eo", "pid=,ppid="])
            .output()
        {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let mut parts = line.split_whitespace();
                if let (Some(child), Some(parent)) = (parts.next(), parts.next())
                    && let (Ok(child), Ok(parent)) = (child.parse::<u32>(), parent.parse::<u32>())
                {
                    children.entry(parent).or_default().push(child);
                }
            }
        }
        let mut stack = vec![pid];
        let mut descendants = vec![pid];
        while let Some(current) = stack.pop() {
            if let Some(next) = children.get(&current) {
                stack.extend(next.iter().copied());
                descendants.extend(next.iter().copied());
            }
        }
        for target in descendants {
            let _ = std::process::Command::new("kill")
                .args(["-9", &target.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

pub fn find_work_item(root: &Path, id: &str) -> Result<PathBuf> {
    let work = root.join(".base/work");
    let prefix = format!("{id}-");
    for entry in fs::read_dir(&work).with_context(|| format!("cannot read {}", work.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if (name == id || name.starts_with(&prefix)) && entry.path().join("item.md").is_file() {
            return Ok(entry.path());
        }
    }
    bail!("work item `{id}` not found under .base/work")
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
    caps: Caps,
    risk: RiskInput,
    dry_run: bool,
) -> Result<RunReceipt> {
    find_work_item(root, work_item)?;
    let descriptor = descriptor::load(root, runner_name)?;
    if caps.usd <= 0.0 {
        bail!("--budget must be a positive USD cap");
    }
    let loaded_policy = crate::run::risk::load(root)?;
    let (risk_tier, _matched) = crate::run::risk::tier_for(&loaded_policy.policy, &risk.paths);
    if risk_tier == crate::run::risk::RiskTier::High && !risk.allow_high {
        bail!(
            "high-risk paths require --allow-high-risk: {}",
            risk.paths.join(", ")
        );
    }

    let run = slug_for(work_item);
    let run_dir = root.join(".base/runs").join(&run);
    if run_dir.exists() {
        bail!(
            "run `{run}` already exists at {}; use `base run resume {run}` or clear it",
            run_dir.display()
        );
    }
    let receipt = RunReceipt {
        schema: SCHEMA.to_owned(),
        run: run.clone(),
        work_item: work_item.to_owned(),
        runner: runner_name.to_owned(),
        started_at: now(),
        finished_at: None,
        outcome: if dry_run { "planned" } else { "running" }.to_owned(),
        exit_code: None,
        events: 0,
        budget_usd: Some(caps.usd),
        dry_run,
        reason: None,
        spent_usd: 0.0,
        tokens_in: 0,
        tokens_out: 0,
        budget_exceeded: false,
        cost_incomplete: false,
        risk_tier: risk_tier.as_str().to_owned(),
        risk_paths: risk.paths.clone(),
        risk_policy_sha256: loaded_policy.digest.clone(),
        resumed: false,
    };
    if dry_run {
        return Ok(receipt);
    }

    fs::create_dir_all(&run_dir).with_context(|| format!("cannot create {}", run_dir.display()))?;
    write_receipt(&run_dir, &receipt)?;
    attempt(root, receipt, &descriptor, caps, false)
}

pub fn resume(
    root: &Path,
    run: &str,
    caps: Caps,
    runner_override: Option<&str>,
) -> Result<RunReceipt> {
    if caps.usd <= 0.0 {
        bail!("--budget must be a positive USD cap");
    }
    let run_dir = root.join(".base/runs").join(run);
    let mut receipt = read_receipt(&run_dir)?;
    if receipt.dry_run {
        bail!("run `{run}` is a dry-run plan and cannot be resumed");
    }
    if receipt.finished_at.is_some() && receipt.outcome == "completed" {
        bail!("run `{run}` already completed; there is nothing to resume");
    }
    let runner_name = runner_override.unwrap_or(&receipt.runner).to_owned();
    let descriptor = descriptor::load(root, &runner_name)?;
    receipt.runner = runner_name;
    receipt.outcome = "running".to_owned();
    receipt.finished_at = None;
    receipt.reason = None;
    receipt.resumed = true;
    receipt.budget_usd = Some(caps.usd);
    receipt.budget_exceeded = false;
    write_receipt(&run_dir, &receipt)?;
    attempt(root, receipt, &descriptor, caps, true)
}

fn attempt(
    root: &Path,
    mut receipt: RunReceipt,
    descriptor: &RunnerDescriptor,
    caps: Caps,
    resume: bool,
) -> Result<RunReceipt> {
    let run_dir = root.join(".base/runs").join(&receipt.run);
    let context = RunContext {
        repo: root.to_path_buf(),
        run_id: receipt.run.clone(),
        run_dir: run_dir.clone(),
        work_item: receipt.work_item.clone(),
        session: None,
        budget_usd: Some(format!("{}", caps.usd)),
        resume,
    };
    let event_file = descriptor
        .event_file
        .as_deref()
        .map(|template| protocol::substitute(template, &context, None))
        .transpose()?;

    let mut meter = Meter::default();
    let mut offset = 0usize;
    let mut partial = String::new();
    if resume
        && let Some(path) = &event_file
        && Path::new(path).is_file()
    {
        let bytes = fs::read(path).with_context(|| format!("cannot read {path}"))?;
        offset = bytes.len();
        for line in String::from_utf8_lossy(&bytes).lines() {
            if !line.trim().is_empty() {
                let _ = meter.ingest(line);
            }
        }
    }

    if resume {
        // Carry prior spend so a resumed run cannot re-spend the cap; stdout runners have no event
        // file to replay, so the receipt totals are the only record of the first attempt.
        meter.spent = meter.spent.max(receipt.spent_usd);
        meter.tokens_in = meter.tokens_in.max(receipt.tokens_in);
        meter.tokens_out = meter.tokens_out.max(receipt.tokens_out);
        meter.events = meter.events.max(receipt.events);
        meter.cost_incomplete |= receipt.cost_incomplete;
    }

    let mut command = protocol::child_command(descriptor, &context)?;
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot spawn runner `{}`", receipt.runner))?;
    let pid = child.id();
    let pid_path = run_dir.join("run.pid");
    let _ = fs::write(&pid_path, format!("{pid}\n"));

    let (sender, receiver) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
    }
    let (stderr_sender, stderr_receiver) = mpsc::channel::<String>();
    if let Some(stderr) = child.stderr.take() {
        thread::spawn(move || {
            let mut captured = Vec::new();
            let _ = stderr.take(64 * 1024).read_to_end(&mut captured);
            let _ = stderr_sender.send(String::from_utf8_lossy(&captured).trim().to_owned());
        });
    }

    let started = Instant::now();
    let mut parse_error: Option<String> = None;
    let mut breach: Option<&'static str> = None;

    loop {
        let mut lines: Vec<String> = Vec::new();
        while let Ok(line) = receiver.try_recv() {
            lines.push(line);
        }
        if descriptor.event_source == EventSource::File
            && let Some(path) = &event_file
        {
            lines.extend(read_new_lines(Path::new(path), &mut offset, &mut partial));
        }
        for line in lines {
            if let Err(error) = meter.ingest(&line) {
                parse_error = Some(error);
                breach = Some("failure");
                break;
            }
        }
        if parse_error.is_some() {
            break;
        }
        if let Some(kind) = cap_breach(&caps, &meter, started) {
            breach = Some(kind);
            break;
        }
        if child.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }

    let exit = if breach.is_some() {
        kill_pid_tree(pid);
        child.wait().ok()
    } else {
        child.wait().ok()
    };
    let _ = fs::remove_file(&pid_path);

    while let Ok(line) = receiver.try_recv() {
        let _ = meter.ingest(&line);
    }
    if descriptor.event_source == EventSource::File
        && let Some(path) = &event_file
        && Path::new(path).is_file()
    {
        for line in read_new_lines(Path::new(path), &mut offset, &mut partial) {
            let _ = meter.ingest(&line);
        }
    }

    let stderr = stderr_receiver
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_default();

    let (outcome, budget_exceeded, reason) = if let Some(error) = parse_error {
        ("failure".to_owned(), false, Some(error))
    } else if let Some(kind) = breach {
        (
            kind.to_owned(),
            kind == "budget-exceeded",
            (!stderr.is_empty()).then_some(stderr),
        )
    } else {
        let outcome = outcome_label(protocol::map_exit(exit.and_then(|status| status.code())));
        let reason = (!outcome.eq("completed") && !stderr.is_empty()).then_some(stderr);
        (outcome, false, reason)
    };

    receipt.finished_at = Some(now());
    receipt.outcome = outcome;
    receipt.exit_code = exit.and_then(|status| status.code());
    receipt.events = meter.events;
    receipt.spent_usd = round2(meter.spent);
    receipt.tokens_in = meter.tokens_in;
    receipt.tokens_out = meter.tokens_out;
    receipt.budget_exceeded = budget_exceeded;
    receipt.cost_incomplete = meter.cost_incomplete;
    receipt.reason = reason;
    receipt.budget_usd = Some(caps.usd);

    // An operator abort wins over the supervisor's own final write: never rewrite an aborted run
    // as completed after the runner happened to exit.
    if run_dir.join("aborted").is_file() {
        receipt.outcome = "aborted".to_owned();
        receipt.finished_at = Some(now());
        if receipt.reason.is_none() {
            receipt.reason = Some("aborted by operator".to_owned());
        }
        receipt.budget_exceeded = false;
        write_receipt(&run_dir, &receipt)?;
        return Ok(receipt);
    }

    write_receipt(&run_dir, &receipt)?;
    Ok(receipt)
}

fn cap_breach(caps: &Caps, meter: &Meter, started: Instant) -> Option<&'static str> {
    if meter.spent > caps.usd + 1e-9 {
        return Some("budget-exceeded");
    }
    if let Some(max) = caps.max_tokens
        && meter.tokens_in + meter.tokens_out > max
    {
        return Some("budget-exceeded");
    }
    if let Some(minutes) = caps.max_wall_minutes
        && started.elapsed() > Duration::from_secs(minutes.saturating_mul(60))
    {
        return Some("timeout");
    }
    None
}

fn read_new_lines(path: &Path, offset: &mut usize, partial: &mut String) -> Vec<String> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    if bytes.len() <= *offset {
        return Vec::new();
    }
    partial.push_str(&String::from_utf8_lossy(&bytes[*offset..]));
    *offset = bytes.len();
    let mut lines = Vec::new();
    while let Some(position) = partial.find('\n') {
        let line = partial[..position].trim_end_matches('\r').to_owned();
        partial.drain(..=position);
        if !line.trim().is_empty() {
            lines.push(line);
        }
    }
    lines
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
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
    // The kill switch must actually kill: the supervisor records its pid at spawn.
    if let Ok(text) = fs::read_to_string(run_dir.join("run.pid"))
        && let Ok(pid) = text.trim().parse::<u32>()
    {
        kill_pid_tree(pid);
    }
    let marker = run_dir.join("aborted");
    fs::write(&marker, reason.unwrap_or("aborted by operator"))
        .with_context(|| format!("cannot write {}", marker.display()))?;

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
    let temporary = run_dir.join("run.json.tmp");
    fs::write(&temporary, text).with_context(|| format!("cannot write {}", temporary.display()))?;
    if fs::rename(&temporary, &path).is_err() {
        // Windows refuses to rename over an existing file.
        let _ = fs::remove_file(&path);
        fs::rename(&temporary, &path)
            .with_context(|| format!("cannot replace {}", path.display()))?;
    }
    Ok(())
}

fn now() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}
