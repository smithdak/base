use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::cli::{ObserveArgs, ObserveCommand, ReportFormat};
use crate::observe::metrics::{self, EvidenceIndex, MetricsReport, Window};

use super::print_json;

pub fn run(project_root: &Path, args: ObserveArgs, json: bool) -> Result<()> {
    match args.command {
        ObserveCommand::Ingest { since } => {
            let config = crate::config::Config::load(project_root)?;
            ensure_observe_enabled(&config)?;
            let mut deny = config.security.deny_read_paths.clone();
            if let Some(observe) = &config.observe {
                deny.extend(observe.redact_paths.iter().cloned());
            }
            let report = crate::observe::store::ingest(project_root, &deny, since.as_deref())?;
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
        ObserveCommand::Report {
            format,
            since,
            repo,
        } => {
            let config = crate::config::Config::load(project_root)?;
            ensure_observe_enabled(&config)?;
            let root: PathBuf = match repo {
                Some(path) => crate::find_project_root(&path)?,
                None => project_root.to_path_buf(),
            };
            let window = resolve_window(since.as_deref())?;
            let events = metrics::load_events(&root)?;
            let evidence = EvidenceIndex::scan(&root)?;
            let generated_at = chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string();
            let report = metrics::compute(&events, &window, &evidence, generated_at);
            let format = if json && format == ReportFormat::Text {
                ReportFormat::Json
            } else {
                format
            };
            match format {
                ReportFormat::Json => print_json(&report),
                ReportFormat::Text => {
                    print_text(&report);
                    Ok(())
                }
                ReportFormat::Html => {
                    println!("{}", render_html(&report));
                    Ok(())
                }
            }
        }
        ObserveCommand::Attribution { rule } => {
            let config = crate::config::Config::load(project_root)?;
            ensure_observe_enabled(&config)?;
            let canon = crate::canon::Canon::load(&crate::base_home()?, project_root, &config)?;
            let window = resolve_window(None)?;
            let events = metrics::load_events(project_root)?;
            let generated_at = chrono::Utc::now()
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string();
            let report = crate::observe::attribution::compute(
                &canon,
                &events,
                &window,
                rule.as_deref(),
                generated_at,
            )?;
            if json {
                return print_json(&report);
            }
            print_attribution(&report);
            Ok(())
        }
        ObserveCommand::Prune { before, dry_run } => {
            let config = crate::config::Config::load(project_root)?;
            let retention_days = config
                .observe
                .as_ref()
                .and_then(|observe| observe.retention_days)
                .unwrap_or(90);
            let cutoff = before.unwrap_or_else(|| {
                (chrono::Utc::now().date_naive()
                    - chrono::Duration::days(i64::from(retention_days)))
                .format("%Y-%m-%d")
                .to_string()
            });
            let report = crate::observe::store::prune(project_root, &cutoff, dry_run)?;
            if json {
                return print_json(&report);
            }
            println!(
                "observe prune{}: cutoff {}, {} file(s){}",
                if dry_run { " (dry run)" } else { "" },
                report.cutoff,
                report.deleted.len(),
                if dry_run {
                    " would be deleted"
                } else {
                    " deleted"
                }
            );
            for file in &report.deleted {
                println!("  {file}");
            }
            println!("receipt: {}", report.receipt);
            Ok(())
        }
    }
}

fn ensure_observe_enabled(config: &crate::config::Config) -> Result<()> {
    if config.observe.as_ref().and_then(|observe| observe.enabled) == Some(false) {
        bail!(
            "observe is disabled in `.base/base.toml` (`[observe] enabled = false`); set `enabled = true` to collect or report telemetry"
        );
    }
    Ok(())
}

fn print_attribution(report: &crate::observe::attribution::AttributionReport) {
    println!(
        "Base observe attribution — {} → {} ({} tool events)",
        report.window.from, report.window.to, report.tool_events
    );
    println!();
    println!(
        "{:<40} {:<12} {:>8} {:>8} {:>8} {:>10}",
        "RULE", "SCOPE", "TOKENS", "DENIALS", "/100", "TOK/DENY"
    );
    for rule in &report.rules {
        println!(
            "{:<40} {:<12} {:>8} {:>8} {:>8} {:>10}",
            rule.id,
            rule.scope,
            rule.tokens,
            rule.denials,
            format_option(rule.deny_per_100_tool_events),
            format_option(rule.tokens_per_deny)
        );
    }
    if report.rules.iter().all(|rule| !rule.fired) {
        println!();
        println!("no rule denials in this window");
    }
    println!();
    println!("skills (usage not instrumented in base.event/v1):");
    for skill in &report.skills {
        println!(
            "  {:<30} {:>6} tokens  {} resource(s)",
            skill.id, skill.tokens, skill.resources
        );
    }
}

fn format_option(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| format!("{value}"))
}

fn resolve_window(since: Option<&str>) -> Result<Window> {
    let today = chrono::Utc::now().date_naive();
    let to = today.format("%Y-%m-%d").to_string();
    let from = match since {
        Some(date) => {
            chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .with_context(|| format!("--since `{date}` must be YYYY-MM-DD"))?;
            date.to_owned()
        }
        None => (today - chrono::Duration::days(30))
            .format("%Y-%m-%d")
            .to_string(),
    };
    if from > to {
        bail!("--since `{from}` is after the report end `{to}`");
    }
    Ok(Window { from, to })
}

fn print_text(report: &MetricsReport) {
    println!(
        "Base observe report — {} → {}",
        report.window.from, report.window.to
    );
    println!();
    for metric in &report.metrics {
        let label = match &metric.group {
            Some(group) => format!("{}[{}={}]", metric.id, group.dimension, group.value),
            None => metric.id.to_owned(),
        };
        let value = match metric.value {
            Some(value) => format!("{value}"),
            None => format!(
                "inconclusive ({})",
                metric.reason.unwrap_or("insufficient evidence")
            ),
        };
        println!("{label:<52} {value:>24}  n={}", metric.n);
    }
    println!();
    println!(
        "diagnostics: self_asserted={} orphan={} items_without_evidence={}",
        report.diagnostics.self_asserted_events,
        report.diagnostics.orphan_events,
        report.diagnostics.items_without_evidence
    );
}

fn render_html(report: &MetricsReport) -> String {
    let mut out = String::new();
    out.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    out.push_str("<title>Base observe report</title><style>");
    out.push_str(
        "body{font:16px/1.5 system-ui,sans-serif;margin:2rem;max-width:70rem;color:#1f2328}\
         h1{font-size:1.4rem;margin:0 0 .25rem}p.window{color:#59636e;margin:0 0 1.5rem}\
         table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:.5rem .75rem;\
         border-bottom:1px solid #d1d9e0}td.num{text-align:right;font-variant-numeric:tabular-nums}\
         .inconclusive{color:#9a6700}.diag{color:#59636e;margin-top:1rem;font-size:.9rem}",
    );
    out.push_str("</style></head><body><h1>Base observe report</h1>");
    out.push_str(&format!(
        "<p class=\"window\">Window {} → {}</p>",
        escape(&report.window.from),
        escape(&report.window.to)
    ));
    out.push_str("<table><thead><tr><th>Metric</th><th>Value</th><th>n</th></tr></thead><tbody>");
    for metric in &report.metrics {
        let label = match &metric.group {
            Some(group) => format!(
                "{}[{}={}]",
                metric.id,
                group.dimension,
                escape(&group.value)
            ),
            None => metric.id.to_owned(),
        };
        let (cell_class, value) = match metric.value {
            Some(value) => (" class=\"num\"", format!("{value}")),
            None => (
                " class=\"num inconclusive\"",
                format!(
                    "inconclusive ({})",
                    escape(metric.reason.unwrap_or("insufficient evidence"))
                ),
            ),
        };
        out.push_str(&format!(
            "<tr><td>{label}</td><td{cell_class}>{value}</td><td class=\"num\">{}</td></tr>",
            metric.n
        ));
    }
    out.push_str("</tbody></table>");
    out.push_str(&format!(
        "<p class=\"diag\">self_asserted={} orphan={} items_without_evidence={}</p></body></html>",
        report.diagnostics.self_asserted_events,
        report.diagnostics.orphan_events,
        report.diagnostics.items_without_evidence
    ));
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
