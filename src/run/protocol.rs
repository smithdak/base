//! Runner spawn and event-stream contract (CONTRACT §4.2).

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::observe::event::Event;
use crate::run::descriptor::RunnerDescriptor;

#[derive(Debug, Clone)]
pub struct RunContext {
    pub repo: PathBuf,
    pub run_id: String,
    pub run_dir: PathBuf,
    pub work_item: String,
    pub session: Option<String>,
    pub budget_usd: Option<String>,
    pub resume: bool,
}

/// Render a path for a child process: strip the Windows verbatim prefix and use forward slashes.
fn portable(path: &Path) -> String {
    let text = path.display().to_string();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.replace('\\', "/")
}

/// Substitute only declared tokens; anything else that still looks like a token is an error.
pub fn substitute(
    template: &str,
    context: &RunContext,
    event_file: Option<&Path>,
) -> Result<String> {
    let mut rendered = template.to_owned();
    let pairs = [
        ("{repo}", portable(&context.repo)),
        ("{run_id}", context.run_id.clone()),
        ("{run_dir}", portable(&context.run_dir)),
        ("{work_item}", context.work_item.clone()),
        ("{session}", context.session.clone().unwrap_or_default()),
        (
            "{budget_usd}",
            context.budget_usd.clone().unwrap_or_default(),
        ),
        ("{event_file}", event_file.map(portable).unwrap_or_default()),
    ];
    for (token, value) in pairs {
        rendered = rendered.replace(token, &value);
    }
    if rendered.contains('{') && rendered.contains('}') {
        bail!("unsubstituted token in runner template `{template}`");
    }
    Ok(rendered)
}

pub fn child_command(descriptor: &RunnerDescriptor, context: &RunContext) -> Result<Command> {
    let event_file = match &descriptor.event_file {
        Some(template) => Some(PathBuf::from(substitute(template, context, None)?)),
        None => None,
    };

    let mut command = Command::new(&descriptor.command);
    for argument in &descriptor.args {
        command.arg(substitute(argument, context, event_file.as_deref())?);
    }
    match &descriptor.cwd {
        Some(template) => command.current_dir(substitute(template, context, None)?),
        None => command.current_dir(&context.repo),
    };
    command
        .env("BASE_RUN_ID", &context.run_id)
        .env("BASE_RUN_DIR", &context.run_dir)
        .env("BASE_WORK_ITEM", &context.work_item)
        .env(
            "BASE_BUDGET_USD",
            context.budget_usd.clone().unwrap_or_default(),
        )
        .env("BASE_RESUME", if context.resume { "1" } else { "0" })
        .env_remove("BASE_SIGNING_KEY")
        .env_remove("BASE_ATTEST_KEY");
    match &context.session {
        Some(session) => command.env("BASE_SESSION", session),
        None => command.env_remove("BASE_SESSION"),
    };
    for name in &descriptor.env {
        if let Ok(value) = std::env::var(name) {
            command.env(name, value);
        }
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(command)
}

pub fn read_events(path: &Path) -> Result<Vec<Event>> {
    let file = fs::File::open(path)
        .with_context(|| format!("cannot read runner event file {}", path.display()))?;
    let mut events = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line.context("cannot read runner event stream")?;
        if line.trim().is_empty() {
            continue;
        }
        events.push(parse_event_line(&line)?);
    }
    Ok(events)
}

pub fn parse_event_line(line: &str) -> Result<Event> {
    let event: Event = serde_json::from_str(line).context("runner emitted invalid JSON")?;
    event
        .validate()
        .context("runner emitted an invalid base.event/v1 event")?;
    Ok(event)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerOutcome {
    Completed,
    PolicyDenied,
    BudgetExceeded,
    Failure,
    Timeout,
    Other(i32),
}

impl RunnerOutcome {
    pub fn is_failure(self) -> bool {
        !matches!(self, Self::Completed)
    }
}

pub fn map_exit(code: Option<i32>) -> RunnerOutcome {
    match code {
        Some(0) => RunnerOutcome::Completed,
        Some(10) => RunnerOutcome::PolicyDenied,
        Some(20) => RunnerOutcome::BudgetExceeded,
        Some(30) => RunnerOutcome::Failure,
        Some(40) => RunnerOutcome::Timeout,
        Some(other) => RunnerOutcome::Other(other),
        None => RunnerOutcome::Failure,
    }
}
