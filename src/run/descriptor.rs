//! `base.runner/v1` descriptors (CONTRACT §4.1).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::config::validate_id;

pub const SCHEMA: &str = "base.runner/v1";
pub const KNOWN_CAPABILITIES: &[&str] = &[
    "fs.read",
    "fs.write",
    "shell.exec",
    "git.push",
    "mcp.call",
    "net.fetch",
    "web.search",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventSource {
    #[default]
    Stdout,
    File,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerDescriptor {
    pub schema: String,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(rename = "event-source", default)]
    pub event_source: EventSource,
    #[serde(rename = "event-file", default)]
    pub event_file: Option<String>,
    #[serde(rename = "heartbeat-seconds", default = "default_heartbeat")]
    pub heartbeat_seconds: u64,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

fn default_heartbeat() -> u64 {
    30
}

pub fn runners_dir(root: &Path) -> PathBuf {
    root.join(".base/runners")
}

pub fn load(root: &Path, name: &str) -> Result<RunnerDescriptor> {
    validate_id(name, "runner")?;
    let path = runners_dir(root).join(format!("{name}.toml"));
    let text = fs::read_to_string(&path)
        .with_context(|| format!("cannot read runner descriptor {}", path.display()))?;
    let descriptor: RunnerDescriptor = toml::from_str(&text)
        .with_context(|| format!("invalid runner descriptor {}", path.display()))?;
    validate(&descriptor, name)?;
    Ok(descriptor)
}

pub fn list(root: &Path) -> Result<Vec<String>> {
    let directory = runners_dir(root);
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = fs::read_dir(&directory)
        .with_context(|| format!("cannot read {}", directory.display()))?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension().is_some_and(|ext| ext == "toml"))
                .then(|| {
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(str::to_owned)
                })
                .flatten()
        })
        .collect();
    names.sort();
    Ok(names)
}

fn validate(descriptor: &RunnerDescriptor, expected: &str) -> Result<()> {
    if descriptor.schema != SCHEMA {
        bail!(
            "runner `{expected}` schema must be `{SCHEMA}`, got `{}`",
            descriptor.schema
        );
    }
    if descriptor.name != expected {
        bail!(
            "runner descriptor name `{}` does not match its file `{expected}.toml`",
            descriptor.name
        );
    }
    if descriptor.command.trim().is_empty() || descriptor.command.chars().any(char::is_control) {
        bail!("runner `{expected}` command must be non-empty without control characters");
    }
    if descriptor.event_source == EventSource::File && descriptor.event_file.is_none() {
        bail!("runner `{expected}` uses `event-source = \"file\"` without `event-file`");
    }
    if !(1..=3600).contains(&descriptor.heartbeat_seconds) {
        bail!("runner `{expected}` heartbeat-seconds must be 1..=3600");
    }
    for capability in &descriptor.capabilities {
        if !KNOWN_CAPABILITIES.contains(&capability.as_str()) {
            bail!("runner `{expected}` declares unknown capability `{capability}`");
        }
    }
    for name in &descriptor.env {
        let valid = !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
            && name
                .as_bytes()
                .first()
                .is_some_and(|byte| byte.is_ascii_uppercase() || *byte == b'_');
        if !valid {
            bail!("runner `{expected}` env entry `{name}` must be an environment variable name");
        }
    }
    Ok(())
}
