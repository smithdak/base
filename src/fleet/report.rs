//! Fleet report and trend (`base.fleet.report/v1`).

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::fleet::model::FleetSnapshot;

pub const SCHEMA: &str = "base.fleet.report/v1";

#[derive(Debug, Serialize)]
pub struct FleetReport {
    pub schema: &'static str,
    pub generated_at: String,
    pub current: FleetSnapshot,
    pub previous: Option<FleetSnapshot>,
    pub delta: Delta,
}

#[derive(Debug, Default, Serialize)]
pub struct Delta {
    pub governed: i64,
    pub legacy: i64,
    pub unmanaged: i64,
    pub errors: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// Load committed snapshots, oldest first. Corrupt files are skipped; an empty history is empty,
/// not an error — the caller decides whether that is fatal.
pub fn load_snapshots(directory: &Path) -> Result<Vec<FleetSnapshot>> {
    let snapshots = directory.join(".base/fleet/snapshots");
    let mut loaded = Vec::new();
    if !snapshots.is_dir() {
        return Ok(loaded);
    }
    let mut files: Vec<_> = fs::read_dir(&snapshots)
        .with_context(|| format!("cannot read {}", snapshots.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        if let Ok(snapshot) = serde_json::from_str::<FleetSnapshot>(&text) {
            loaded.push(snapshot);
        }
    }
    loaded.sort_by(|left, right| left.generated_at.cmp(&right.generated_at));
    Ok(loaded)
}

pub fn save_snapshot(directory: &Path, snapshot: &FleetSnapshot) -> Result<()> {
    let snapshots = directory.join(".base/fleet/snapshots");
    fs::create_dir_all(&snapshots)
        .with_context(|| format!("cannot create {}", snapshots.display()))?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
    let path = snapshots.join(format!("{stamp}.json"));
    let text = serde_json::to_string_pretty(snapshot).context("cannot encode fleet snapshot")?;
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}

pub fn build(current: FleetSnapshot, previous: Option<FleetSnapshot>) -> FleetReport {
    let delta = match &previous {
        Some(previous) => delta_between(previous, &current),
        None => Delta {
            governed: current.summary.governed as i64,
            legacy: current.summary.legacy as i64,
            unmanaged: current.summary.unmanaged as i64,
            errors: current.summary.errors as i64,
            added: current.repos.iter().map(|repo| repo.name.clone()).collect(),
            removed: Vec::new(),
        },
    };
    FleetReport {
        schema: SCHEMA,
        generated_at: chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string(),
        current,
        previous,
        delta,
    }
}

fn delta_between(previous: &FleetSnapshot, current: &FleetSnapshot) -> Delta {
    let before: BTreeSet<&str> = previous
        .repos
        .iter()
        .map(|repo| repo.name.as_str())
        .collect();
    let after: BTreeSet<&str> = current
        .repos
        .iter()
        .map(|repo| repo.name.as_str())
        .collect();
    Delta {
        governed: current.summary.governed as i64 - previous.summary.governed as i64,
        legacy: current.summary.legacy as i64 - previous.summary.legacy as i64,
        unmanaged: current.summary.unmanaged as i64 - previous.summary.unmanaged as i64,
        errors: current.summary.errors as i64 - previous.summary.errors as i64,
        added: after
            .difference(&before)
            .map(|name| (*name).to_owned())
            .collect(),
        removed: before
            .difference(&after)
            .map(|name| (*name).to_owned())
            .collect(),
    }
}

pub fn render_html(report: &FleetReport) -> String {
    let mut out = String::new();
    out.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    out.push_str("<title>Base fleet report</title><style>");
    out.push_str(
        "body{font:16px/1.5 system-ui,sans-serif;margin:2rem;max-width:72rem;color:#1f2328}\
         h1{font-size:1.4rem;margin:0 0 .25rem}p.meta{color:#59636e;margin:0 0 1.5rem}\
         table{border-collapse:collapse;width:100%;margin-bottom:1.5rem}\
         th,td{text-align:left;padding:.5rem .75rem;border-bottom:1px solid #d1d9e0}\
         td.num{text-align:right;font-variant-numeric:tabular-nums}\
         .up{color:#1a7f37}.down{color:#cf222e}.flat{color:#59636e}",
    );
    out.push_str("</style></head><body><h1>Base fleet report</h1>");
    out.push_str(&format!(
        "<p class=\"meta\">org {} · source {} · {} repos · window ending {}</p>",
        escape(&report.current.org),
        escape(&report.current.source),
        report.current.summary.total,
        escape(&report.current.generated_at)
    ));
    out.push_str(
        "<table><thead><tr><th>Status</th><th>Current</th><th>Delta</th></tr></thead><tbody>",
    );
    for (label, current, delta) in [
        (
            "governed",
            report.current.summary.governed,
            report.delta.governed,
        ),
        ("legacy", report.current.summary.legacy, report.delta.legacy),
        (
            "unmanaged",
            report.current.summary.unmanaged,
            report.delta.unmanaged,
        ),
        ("errors", report.current.summary.errors, report.delta.errors),
    ] {
        let (class, sign) = if delta > 0 {
            ("up", "+")
        } else if delta < 0 {
            ("down", "")
        } else {
            ("flat", "")
        };
        out.push_str(&format!(
            "<tr><td>{label}</td><td class=\"num\">{current}</td><td class=\"num {class}\">{sign}{delta}</td></tr>"
        ));
    }
    out.push_str("</tbody></table>");
    out.push_str("<table><thead><tr><th>Repository</th><th>Status</th><th>Schema</th><th>Targets</th></tr></thead><tbody>");
    for repo in &report.current.repos {
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td class=\"num\">{}</td><td>{}</td></tr>",
            escape(&repo.name),
            escape(&repo.status),
            repo.schema
                .map_or_else(|| "-".to_owned(), |value| value.to_string()),
            escape(&repo.targets.join(", "))
        ));
    }
    out.push_str("</tbody></table>");
    if !report.delta.added.is_empty() || !report.delta.removed.is_empty() {
        out.push_str("<p class=\"meta\">");
        if !report.delta.added.is_empty() {
            out.push_str(&format!(
                "added: {}<br>",
                escape(&report.delta.added.join(", "))
            ));
        }
        if !report.delta.removed.is_empty() {
            out.push_str(&format!(
                "removed: {}",
                escape(&report.delta.removed.join(", "))
            ));
        }
        out.push_str("</p>");
    }
    out.push_str("</body></html>");
    out
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
