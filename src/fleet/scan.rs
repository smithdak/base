//! Fleet scan: turn a source into a posture snapshot.

use anyhow::{Context, Result};

use crate::fleet::model::{CacheStats, FleetSnapshot, RepoPosture, SCHEMA};
use crate::fleet::source::FleetSource;

pub fn scan(source: &dyn FleetSource, org: &str) -> Result<FleetSnapshot> {
    let mut repos = Vec::new();
    for name in source.list()? {
        repos.push(posture(source, &name));
    }
    Ok(build(org, source.label(), repos, CacheStats::default()))
}

pub(crate) fn build(
    org: &str,
    source: &'static str,
    repos: Vec<RepoPosture>,
    cache: CacheStats,
) -> FleetSnapshot {
    let mut snapshot = FleetSnapshot {
        schema: SCHEMA.to_owned(),
        org: org.to_owned(),
        source: source.to_owned(),
        generated_at: chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string(),
        repos,
        summary: Default::default(),
        cache,
    };
    snapshot.summarize();
    snapshot
}

pub(crate) fn posture(source: &dyn FleetSource, name: &str) -> RepoPosture {
    let base_toml = match source.read(name, ".base/base.toml") {
        Ok(found) => found,
        Err(error) => return failed(name, error.to_string()),
    };
    let Some(bytes) = base_toml else {
        return RepoPosture {
            name: name.to_owned(),
            status: "unmanaged".to_owned(),
            schema: None,
            targets: Vec::new(),
            packs: Vec::new(),
            has_lock: false,
            error: None,
        };
    };
    let (schema, targets, packs) = match parse(&bytes) {
        Ok(parsed) => parsed,
        Err(error) => return failed(name, error.to_string()),
    };
    let has_lock = source
        .read(name, ".base/base.lock")
        .ok()
        .flatten()
        .is_some();
    RepoPosture {
        name: name.to_owned(),
        status: if schema >= 3 && has_lock {
            "governed".to_owned()
        } else {
            "legacy".to_owned()
        },
        schema: Some(schema),
        targets,
        packs,
        has_lock,
        error: None,
    }
}

fn failed(name: &str, error: String) -> RepoPosture {
    RepoPosture {
        name: name.to_owned(),
        status: "error".to_owned(),
        schema: None,
        targets: Vec::new(),
        packs: Vec::new(),
        has_lock: false,
        error: Some(error),
    }
}

fn parse(bytes: &[u8]) -> Result<(u32, Vec<String>, Vec<String>)> {
    let text = std::str::from_utf8(bytes).context("base.toml is not UTF-8")?;
    let value: toml::Value = toml::from_str(text).context("base.toml is not valid TOML")?;
    let schema = value
        .get("version")
        .and_then(toml::Value::as_integer)
        .unwrap_or(0) as u32;
    let targets = value
        .get("targets")
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let packs = value
        .get("packs")
        .and_then(toml::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|pack| pack.get("id").and_then(toml::Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok((schema, targets, packs))
}
