use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::Utc;

use crate::cli::IngestArgs;
use crate::ingest::{self, CanonKind, Category, FleetIngestion, Ingestion};

use super::{
    escape_html, grade_color, print_json, score_color, validate_run_slug, write_output_file,
};

pub fn run(project_root: Option<&Path>, args: IngestArgs, json: bool) -> Result<()> {
    if args.fleet {
        return run_fleet(args, json);
    }

    let mut ingestion = ingest::ingest(&args.path)?;
    if let Some(scaffold_dir) = &args.scaffold {
        let mut options = ingest::ScaffoldOptions {
            out_canon_dir: scaffold_dir.clone(),
            ..ingest::ScaffoldOptions::default()
        };
        if let Some(root) = project_root
            && let Ok(config) = crate::config::Config::load(root)
        {
            options.default_branch = config.default_branch.clone();
            if let Ok(home) = crate::base_home()
                && let Ok(canon) = crate::canon::Canon::load(&home, root, &config)
            {
                options.existing_pipeline_ids = canon.pipelines.keys().cloned().collect();
                options.existing_agent_ids = canon.agents.keys().cloned().collect();
                options.existing_skill_ids = canon.skills.keys().cloned().collect();
                options.existing_rule_ids = canon.rules.keys().cloned().collect();
            }
        }
        ingestion.scaffold = Some(ingest::scaffold_canon(
            Path::new(&ingestion.root),
            &ingestion,
            &options,
        )?);
    }
    let report = render_report(&ingestion);

    let evidence = match args.run.as_deref() {
        Some(slug) => {
            let root =
                project_root.context("recording `--run` evidence requires a Base project")?;
            Some(write_evidence(root, slug, &ingestion, &report)?)
        }
        None => None,
    };

    if let Some(report_path) = &args.report {
        let is_html = is_html_path(report_path);
        let content = if is_html {
            render_html_report(&ingestion)
        } else {
            report.clone()
        };
        write_output_file(report_path, &content)?;
    }

    if json {
        print_json(&ingestion)?;
    } else {
        print!("{report}");
        if let Some((json_path, md_path)) = &evidence {
            println!("evidence: {json_path} and {md_path}");
        }
        if let Some(report_path) = &args.report {
            println!("report: {}", report_path.display());
        }
    }

    if let Some(min_score) = args.min_score
        && ingestion.scorecard.overall < min_score
    {
        anyhow::bail!(
            "governance scorecard {}/100 (Grade {}) is below required minimum {min_score}/100",
            ingestion.scorecard.overall,
            ingestion.scorecard.grade
        );
    }

    Ok(())
}

fn is_html_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

fn run_fleet(args: IngestArgs, json: bool) -> Result<()> {
    if args.run.is_some() {
        anyhow::bail!(
            "--run evidence recording applies to single-repository ingestion; use --report for fleet output"
        );
    }
    let mut fleet = ingest::ingest_fleet(&args.path)?;
    if let Some(baseline_path) = &args.baseline {
        let baseline = ingest::load_fleet_baseline(baseline_path)?;
        fleet.diff = Some(ingest::diff_fleet(
            &baseline,
            &fleet,
            &baseline_path.display().to_string(),
        ));
    }
    if args.remediate {
        fleet.remediation = ingest::build_fleet_remediation(&fleet);
    }
    let mut report = render_fleet_report(&fleet);
    if args.remediate {
        let _ = writeln!(report);
        let _ = writeln!(report, "## GitOps Remediation Plan");
        let _ = writeln!(report);
        if fleet.remediation.is_empty() {
            let _ = writeln!(
                report,
                "All repositories meet v2 governance targets; no remediation actions required."
            );
        } else {
            for item in &fleet.remediation {
                let _ = writeln!(
                    report,
                    "- **[{}]** `{}` ({}/100) — {}",
                    item.priority.to_uppercase(),
                    item.relative_path,
                    item.overall,
                    item.reason
                );
                for cmd in &item.commands {
                    let _ = writeln!(report, "  - `{cmd}`");
                }
            }
        }
    }

    if let Some(report_path) = &args.report {
        let content = if is_html_path(report_path) {
            render_fleet_html_report(&fleet)
        } else {
            report.clone()
        };
        write_output_file(report_path, &content)?;
    }

    if json {
        print_json(&fleet)?;
    } else {
        print!("{report}");
        if let Some(report_path) = &args.report {
            println!("report: {}", report_path.display());
        }
    }

    if let Some(min_score) = args.min_score
        && fleet.average_overall < min_score
    {
        anyhow::bail!(
            "fleet governance scorecard {}/100 (Grade {}) is below required minimum {min_score}/100",
            fleet.average_overall,
            fleet.grade
        );
    }
    if args.fail_on_regression
        && let Some(diff) = &fleet.diff
        && diff.has_regression
    {
        let regressed_names: Vec<&str> = diff
            .regressed
            .iter()
            .map(|r| r.relative_path.as_str())
            .collect();
        anyhow::bail!(
            "fleet governance regression detected vs `{}` (overall {:+} pts, coverage {:+}%, {} regressed repo(s): {})",
            diff.baseline_path,
            diff.overall_delta,
            diff.coverage_delta,
            regressed_names.len(),
            if regressed_names.is_empty() {
                "fleet average/coverage".to_owned()
            } else {
                regressed_names.join(", ")
            }
        );
    }
    Ok(())
}

fn write_evidence(
    project_root: &Path,
    slug: &str,
    ingestion: &Ingestion,
    report: &str,
) -> Result<(String, String)> {
    validate_run_slug(slug)?;
    let run = project_root.join(".base/runs").join(slug);
    if !run.is_dir() {
        anyhow::bail!("no run folder at .base/runs/{slug}");
    }
    let directory = run.join("evidence/migration");
    fs::create_dir_all(&directory)
        .with_context(|| format!("cannot create {}", directory.display()))?;
    let stem = format!(
        "ingest-{}-p{}",
        Utc::now().format("%Y%m%dT%H%M%S%.3fZ"),
        std::process::id()
    );
    let json_path = directory.join(format!("{stem}.json"));
    let markdown_path = directory.join(format!("{stem}.md"));
    fs::write(&json_path, serde_json::to_vec_pretty(ingestion)?)
        .with_context(|| format!("cannot write {}", json_path.display()))?;
    fs::write(&markdown_path, report.as_bytes())
        .with_context(|| format!("cannot write {}", markdown_path.display()))?;
    Ok((
        relative(project_root, &json_path),
        relative(project_root, &markdown_path),
    ))
}

fn relative(project_root: &Path, path: &Path) -> String {
    path.strip_prefix(project_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn source_kind_label(kind: ingest::SourceKind) -> &'static str {
    match kind {
        ingest::SourceKind::Plugin => "plugin",
        ingest::SourceKind::LooseClaude => "loose .claude/",
        ingest::SourceKind::LooseCursor => "loose .cursor/",
        ingest::SourceKind::LooseCopilot => "loose copilot (.github/)",
        ingest::SourceKind::LooseCodex => "loose codex",
        ingest::SourceKind::LooseGemini => "loose Gemini CLI (.gemini/)",
        ingest::SourceKind::LooseAntigravity => "loose Antigravity (.agents/)",
        ingest::SourceKind::MultiHarness => "multi-harness repository",
    }
}

fn render_report(ingestion: &Ingestion) -> String {
    let mut out = String::new();
    let kind = source_kind_label(ingestion.source_kind);
    let s = &ingestion.summary;
    let sc = &ingestion.scorecard;
    let _ = writeln!(out, "# System understanding: {}", ingestion.root);
    let _ = writeln!(out);
    let _ = writeln!(out, "- source: {} ({kind})", ingestion.root);
    let _ = writeln!(
        out,
        "- harnesses: {}",
        if ingestion.harnesses.is_empty() {
            "none detected".to_owned()
        } else {
            ingestion.harnesses.join(", ")
        }
    );
    let _ = writeln!(out, "- claude dir: {}", ingestion.claude_dir);
    let _ = writeln!(out, "- formats verified: {}", ingestion.format_verified);
    if let Some(plugin) = &ingestion.plugin {
        let _ = writeln!(
            out,
            "- plugin: {} {}",
            plugin.name.as_deref().unwrap_or("(unnamed)"),
            plugin.version.as_deref().unwrap_or("")
        );
    }
    let _ = writeln!(
        out,
        "- inventory: {} agents, {} skills, {} commands, {} policies (+{} other hooks); {} files scanned",
        s.agents, s.skills, s.commands, s.policies, s.other_hooks, s.files_scanned
    );
    let _ = writeln!(
        out,
        "- raw material: {} knowledge, {} state, {} tooling, {} generated dir(s)",
        s.knowledge_dirs, s.state_dirs, s.tooling_dirs, s.generated_dirs
    );

    let _ = writeln!(out, "\n## Executive scorecard\n");
    let _ = writeln!(
        out,
        "- overall: **{}/100 (Grade {})**",
        sc.overall, sc.grade
    );
    let _ = writeln!(
        out,
        "- dimensions: sprawl {}/100 | portability {}/100 | governance {}/100",
        sc.sprawl, sc.portability, sc.governance
    );
    for finding in &sc.findings {
        let _ = writeln!(
            out,
            "- [{} · {}] {}",
            finding.severity, finding.dimension, finding.message
        );
    }

    // Capability signals — the point that drives consolidation.
    if !ingestion.clusters.is_empty() {
        let _ = writeln!(
            out,
            "\n## Capability signals (source is likely over-fragmented)\n"
        );
        for cluster in &ingestion.clusters {
            if cluster.members.is_empty() {
                let _ = writeln!(out, "- {}", cluster.note);
            } else {
                let _ = writeln!(
                    out,
                    "- `{}`: {} — {}",
                    cluster.label,
                    cluster.members.join(", "),
                    cluster.note
                );
            }
        }
    }

    // Definitions — the migratable core, grouped by kind.
    let _ = writeln!(
        out,
        "\n## Definitions (migratable core — redesign, don't mirror)\n"
    );
    write_defs(&mut out, ingestion, "agents", CanonKind::Agent);
    write_defs(&mut out, ingestion, "skills", CanonKind::Skill);
    write_defs(
        &mut out,
        ingestion,
        "commands/pipelines",
        CanonKind::Pipeline,
    );
    write_defs(&mut out, ingestion, "policies (hooks)", CanonKind::Policy);
    write_defs(&mut out, ingestion, "rules", CanonKind::Rule);
    write_defs(&mut out, ingestion, "gates", CanonKind::Gate);
    let other_hooks: Vec<&_> = ingestion
        .definitions
        .iter()
        .filter(|d| d.target.is_none() && d.name.contains('['))
        .collect();
    if !other_hooks.is_empty() {
        let _ = writeln!(
            out,
            "### hooks with no canon lifecycle event ({})",
            other_hooks.len()
        );
        for hook in other_hooks {
            let _ = writeln!(out, "- `{}` ({})", hook.name, first_note(hook));
        }
        let _ = writeln!(out);
    }

    // Harness config — summarized, never canon.
    let c = &ingestion.config;
    if !c.is_empty() {
        let _ = writeln!(out, "## Harness config (not canon — summarized, D-015)\n");
        if c.allow + c.deny + c.ask > 0 {
            let breakdown: Vec<String> = c
                .allow_by_prefix
                .iter()
                .map(|(prefix, n)| format!("{prefix} {n}"))
                .collect();
            let _ = writeln!(
                out,
                "- permissions: {} allow ({}), {} deny, {} ask",
                c.allow,
                if breakdown.is_empty() {
                    "—".to_owned()
                } else {
                    breakdown.join(", ")
                },
                c.deny,
                c.ask
            );
            if !c.gate_candidates.is_empty() {
                let _ = writeln!(
                    out,
                    "  - standing-denial gate candidates: {}",
                    c.gate_candidates.join("; ")
                );
            }
        }
        if !c.mcp_servers.is_empty() {
            let _ = writeln!(
                out,
                "- MCP servers (harness config, not canon): {}",
                c.mcp_servers.join(", ")
            );
        }
        let _ = writeln!(out);
    }

    // Raw material — classified for carry / rebuild / drop.
    if !ingestion.content.is_empty() {
        let _ = writeln!(out, "## Raw material (classify: carry / rebuild / drop)\n");
        for (title, category) in [
            (
                "knowledge — carry the still-true parts",
                Category::Knowledge,
            ),
            ("state/runtime — rebuild, don't copy", Category::State),
            ("tooling — out of canon", Category::Tooling),
            ("generated — out of scope", Category::Generated),
            ("unclassified — review", Category::Unclassified),
        ] {
            let dirs: Vec<&_> = ingestion
                .content
                .iter()
                .filter(|d| d.category == category)
                .collect();
            if dirs.is_empty() {
                continue;
            }
            let _ = writeln!(out, "### {title} ({})", dirs.len());
            for dir in dirs {
                let _ = writeln!(out, "- `{}` — {}", dir.path, dir.note);
            }
            let _ = writeln!(out);
        }
    }

    let _ = writeln!(out, "## What base adds\n");
    for item in &ingestion.improvements {
        let _ = writeln!(out, "- {item}");
    }

    if let Some(scaffold) = &ingestion.scaffold {
        let _ = writeln!(out, "\n## Canonical scaffold (`{}`)\n", scaffold.output_dir);
        let _ = writeln!(
            out,
            "- created: {} definition(s) | skipped: {} | deduplicated: {}",
            scaffold.created.len(),
            scaffold.skipped.len(),
            scaffold.deduplicated.len()
        );
        for item in &scaffold.created {
            let _ = writeln!(
                out,
                "  - `{}` (`{}` <- `{}`)",
                item.destination, item.id, item.source
            );
        }
        let sec = &scaffold.security_suggestions;
        if !sec.protected_paths.is_empty()
            || !sec.deny_read_paths.is_empty()
            || !sec.deny_commands.is_empty()
            || !sec.unmapped_rules.is_empty()
        {
            let _ = writeln!(out, "\n### Security policy suggestions (`[security]`)\n");
            for path in &sec.protected_paths {
                let _ = writeln!(out, "- `protected-paths`: `{path}`");
            }
            for path in &sec.deny_read_paths {
                let _ = writeln!(out, "- `deny-read-paths`: `{path}`");
            }
            for cmd in &sec.deny_commands {
                let _ = writeln!(out, "- `deny-commands`: `{}`", cmd.join(" "));
            }
            for raw in &sec.unmapped_rules {
                let _ = writeln!(out, "- unmapped deny rule (manual review): `{raw}`");
            }
        }
    }

    out
}

fn render_html_report(ingestion: &Ingestion) -> String {
    let sc = &ingestion.scorecard;
    let s = &ingestion.summary;
    let g_color = grade_color(&sc.grade);

    let harness_pills = if ingestion.harnesses.is_empty() {
        "<span class=\"pill muted\">none detected</span>".to_owned()
    } else {
        ingestion
            .harnesses
            .iter()
            .map(|h| format!("<span class=\"pill\">{}</span>", escape_html(h)))
            .collect::<Vec<_>>()
            .join(" ")
    };

    let findings_html = sc
        .findings
        .iter()
        .map(|f| {
            let sev_class = match f.severity.as_str() {
                "high" => "sev-high",
                "medium" => "sev-med",
                "ok" => "sev-ok",
                _ => "sev-low",
            };
            format!(
                "<li class=\"finding\"><span class=\"badge {sev_class}\">{}</span><span class=\"dim\">{}</span><span>{}</span></li>",
                escape_html(&f.severity),
                escape_html(&f.dimension),
                escape_html(&f.message)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let clusters_html = if ingestion.clusters.is_empty() {
        "<p class=\"muted\">No over-fragmentation clusters flagged.</p>".to_owned()
    } else {
        let items = ingestion
            .clusters
            .iter()
            .map(|c| {
                if c.members.is_empty() {
                    format!("<li>{}</li>", escape_html(&c.note))
                } else {
                    format!(
                        "<li><code>{}</code>: {} — {}</li>",
                        escape_html(&c.label),
                        escape_html(&c.members.join(", ")),
                        escape_html(&c.note)
                    )
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("<ul>{items}</ul>")
    };

    let defs_note = if ingestion.definitions.len() > 80 {
        format!(
            "<p class=\"muted\">Showing 80 of {} discovered definitions (use <code>--json</code> for the full list).</p>",
            ingestion.definitions.len()
        )
    } else {
        String::new()
    };

    let defs_rows = if ingestion.definitions.is_empty() {
        "<tr><td colspan=\"4\" class=\"muted\">No harness definitions discovered.</td></tr>"
            .to_owned()
    } else {
        ingestion
            .definitions
            .iter()
            .take(80)
            .map(|d| {
                let kind = d
                    .target
                    .map(|k| format!("{k:?}").to_lowercase())
                    .unwrap_or_else(|| "unmapped".to_owned());
                let fidelity = format!("{:?}", d.fidelity).to_lowercase();
                format!(
                    "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td><code>{}</code></td></tr>",
                    escape_html(&d.name),
                    escape_html(&kind),
                    escape_html(&fidelity),
                    escape_html(&d.source)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let improvements_html = ingestion
        .improvements
        .iter()
        .map(|item| format!("<li>{}</li>", escape_html(item)))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Base Governance &amp; Sprawl Scorecard — {root}</title>
  <style>
    :root {{
      --bg: #0b0f17; --card: #121826; --border: #222b3d; --fg: #e6edf7; --muted: #94a3b8;
      --accent: #38bdf8; --ok: #16a34a; --med: #d97706; --high: #dc2626;
    }}
    @media (prefers-color-scheme: light) {{
      :root {{
        --bg: #f8fafc; --card: #ffffff; --border: #e2e8f0; --fg: #0f172a; --muted: #475569;
        --accent: #0284c7;
      }}
    }}
    @media print {{
      body {{ background: #fff; color: #0f172a; padding: 12px; }}
      .card {{ border-color: #cbd5e1; break-inside: avoid; }}
    }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; padding: 32px 20px; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.5; }}
    .wrap {{ max-width: 960px; margin: 0 auto; display: grid; gap: 20px; }}
    .card {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 20px 24px; min-width: 0; }}
    .hero {{ display: flex; justify-content: space-between; align-items: center; gap: 20px; flex-wrap: wrap; }}
    .grade {{ width: 88px; height: 88px; border-radius: 16px; background: {grade_color}; color: #fff; display: flex; flex-direction: column; align-items: center; justify-content: center; font-weight: 700; flex-shrink: 0; }}
    .grade-letter {{ font-size: 36px; line-height: 1; }}
    .grade-score {{ font-size: 13px; opacity: 0.92; margin-top: 4px; }}
    .eyebrow {{ font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--accent); font-weight: 600; }}
    h1 {{ margin: 4px 0 8px; font-size: 22px; }}
    h2 {{ margin: 0 0 12px; font-size: 16px; }}
    .muted {{ color: var(--muted); font-size: 13px; }}
    .pills {{ display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }}
    .pill {{ background: rgba(56, 189, 248, 0.14); border: 1px solid rgba(56, 189, 248, 0.35); color: var(--accent); padding: 2px 10px; border-radius: 999px; font-size: 12px; font-weight: 600; }}
    .grid3 {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 16px; }}
    .metric-head {{ display: flex; justify-content: space-between; font-size: 14px; font-weight: 600; margin-bottom: 8px; }}
    .bar {{ height: 10px; background: var(--border); border-radius: 999px; overflow: hidden; }}
    .bar > div {{ height: 100%; border-radius: 999px; }}
    ul {{ margin: 0; padding-left: 18px; display: grid; gap: 8px; font-size: 14px; }}
    .findings {{ list-style: none; padding: 0; }}
    .finding {{ display: flex; gap: 10px; align-items: baseline; padding: 8px 0; border-bottom: 1px solid var(--border); }}
    .finding:last-child {{ border-bottom: none; }}
    .badge {{ font-size: 11px; text-transform: uppercase; font-weight: 700; padding: 2px 8px; border-radius: 6px; color: #fff; flex-shrink: 0; }}
    .sev-high {{ background: var(--high); }}
    .sev-med {{ background: var(--med); }}
    .sev-ok {{ background: var(--ok); }}
    .sev-low {{ background: #64748b; }}
    .dim {{ font-size: 12px; font-family: ui-monospace, monospace; color: var(--muted); text-transform: uppercase; min-width: 90px; }}
    .table-wrap {{ width: 100%; overflow-x: auto; }}
    table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
    th, td {{ text-align: left; padding: 8px 10px; border-bottom: 1px solid var(--border); }}
    th {{ color: var(--muted); font-weight: 600; font-size: 12px; text-transform: uppercase; }}
    code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }}
  </style>
</head>
<body>
  <main class="wrap">
    <section class="card hero">
      <div>
        <div class="eyebrow">Base AI Operating-Model Audit · Verified {verified}</div>
        <h1>{root}</h1>
        <div class="muted">Kind: {kind} · {agents} agents · {skills} skills · {commands} pipelines/commands · {policies} policies · {files} files scanned</div>
        <div class="pills">{harness_pills}</div>
      </div>
      <div class="grade">
        <div class="grade-letter">{grade}</div>
        <div class="grade-score">{overall}/100</div>
      </div>
    </section>

    <section class="grid3">
      <div class="card">
        <div class="metric-head"><span>Sprawl Control</span><span>{sprawl}/100</span></div>
        <div class="bar"><div style="width:{sprawl}%;background:{sprawl_color};"></div></div>
        <p class="muted">Penalizes redundant agent families, oversized allowlists, and mixed runtime state.</p>
      </div>
      <div class="card">
        <div class="metric-head"><span>Cross-Harness Portability</span><span>{portability}/100</span></div>
        <div class="bar"><div style="width:{portability}%;background:{port_color};"></div></div>
        <p class="muted">Measures vendor lock-in, non-portable fields, and multi-harness config drift.</p>
      </div>
      <div class="card">
        <div class="metric-head"><span>Governance &amp; Proof</span><span>{governance}/100</span></div>
        <div class="bar"><div style="width:{governance}%;background:{gov_color};"></div></div>
        <p class="muted">Measures lifecycle hooks, standing denials, stage gates, and structured pipelines.</p>
      </div>
    </section>

    <section class="card">
      <h2>Key Audit Findings</h2>
      <ul class="findings">{findings_html}</ul>
    </section>

    <section class="card">
      <h2>Fragmentation &amp; Consolidation Signals</h2>
      {clusters_html}
    </section>

    <section class="card">
      <h2>Discovered Definitions ({def_count})</h2>
      {defs_note}
      <div class="table-wrap"><table>
        <thead><tr><th>Name</th><th>Canon Target</th><th>Fidelity</th><th>Source</th></tr></thead>
        <tbody>{defs_rows}</tbody>
      </table></div>
    </section>

    <section class="card">
      <h2>What Migrating to Base Adds</h2>
      <ul>{improvements_html}</ul>
    </section>
  </main>
</body>
</html>
"#,
        root = escape_html(&ingestion.root),
        verified = escape_html(&ingestion.format_verified),
        kind = escape_html(source_kind_label(ingestion.source_kind)),
        agents = s.agents,
        skills = s.skills,
        commands = s.commands,
        policies = s.policies,
        files = s.files_scanned,
        harness_pills = harness_pills,
        grade_color = g_color,
        grade = escape_html(&sc.grade),
        overall = sc.overall,
        sprawl = sc.sprawl,
        portability = sc.portability,
        governance = sc.governance,
        sprawl_color = score_color(sc.sprawl),
        port_color = score_color(sc.portability),
        gov_color = score_color(sc.governance),
        findings_html = findings_html,
        clusters_html = clusters_html,
        def_count = ingestion.definitions.len(),
        defs_note = defs_note,
        defs_rows = defs_rows,
        improvements_html = improvements_html,
    )
}

fn write_defs(out: &mut String, ingestion: &Ingestion, title: &str, kind: CanonKind) {
    let defs: Vec<&_> = ingestion
        .definitions
        .iter()
        .filter(|d| d.target == Some(kind))
        .collect();
    if defs.is_empty() {
        return;
    }
    let _ = writeln!(out, "### {title} ({})", defs.len());
    for def in defs {
        let fidelity = format!("{:?}", def.fidelity).to_lowercase();
        match &def.description {
            Some(desc) => {
                let _ = writeln!(
                    out,
                    "- `{}` [{fidelity}] — {}",
                    def.name,
                    truncate(desc, 100)
                );
            }
            None => {
                let _ = writeln!(out, "- `{}` [{fidelity}]", def.name);
            }
        }
    }
    let _ = writeln!(out);
}

fn first_note(def: &ingest::Artifact) -> String {
    def.notes.first().cloned().unwrap_or_default()
}

fn escape_md_cell(value: &str) -> String {
    value.replace(['\r', '\n'], " ").replace('|', "\\|")
}

fn render_fleet_report(fleet: &FleetIngestion) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Fleet AI governance audit: {}", fleet.root);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "- overall: **{}/100 (Grade {})** (range {min}..={max})",
        fleet.average_overall,
        fleet.grade,
        min = fleet.min_overall,
        max = fleet.max_overall
    );
    let _ = writeln!(
        out,
        "- coverage: **{}%** ({} of {} repositories managed by Base)",
        fleet.coverage_pct, fleet.governed_count, fleet.repo_count
    );
    let _ = writeln!(
        out,
        "- dimensions: sprawl {}/100 | portability {}/100 | governance {}/100",
        fleet.average_sprawl, fleet.average_portability, fleet.average_governance
    );
    let _ = writeln!(
        out,
        "- inventory: {} agents, {} skills, {} pipelines/commands, {} policies, {} sprawl clusters",
        fleet.total_agents,
        fleet.total_skills,
        fleet.total_commands,
        fleet.total_policies,
        fleet.total_clusters
    );
    if !fleet.harness_adoption.is_empty() {
        let adoption = fleet
            .harness_adoption
            .iter()
            .map(|(h, count)| format!("{h}: {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "- harness adoption: {adoption}");
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Top organization risks");
    for risk in &fleet.top_risks {
        let _ = writeln!(out, "- {risk}");
    }
    if let Some(diff) = &fleet.diff {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Baseline comparison (`{}`)", diff.baseline_path);
        let _ = writeln!(
            out,
            "- fleet delta: overall **{:+}** | sprawl {:+} | portability {:+} | governance {:+} | coverage {:+}% ({:+} governed)",
            diff.overall_delta,
            diff.sprawl_delta,
            diff.portability_delta,
            diff.governance_delta,
            diff.coverage_delta,
            diff.governed_delta
        );
        let _ = writeln!(
            out,
            "- status: {} (regressed: {}, improved: {}, added: {}, removed: {}, unchanged: {})",
            if diff.has_regression {
                "REGRESSION"
            } else {
                "PASS"
            },
            diff.regressed.len(),
            diff.improved.len(),
            diff.added.len(),
            diff.removed.len(),
            diff.unchanged_count
        );
        if !diff.regressed.is_empty() {
            let _ = writeln!(out, "- regressed repositories:");
            for r in &diff.regressed {
                let _ = writeln!(
                    out,
                    "  - `{}`: {} ({}) -> {} ({}) ({:+})",
                    r.relative_path,
                    r.baseline_overall,
                    r.baseline_grade,
                    r.current_overall,
                    r.current_grade,
                    r.delta
                );
            }
        }
        if !diff.improved.is_empty() {
            let _ = writeln!(out, "- improved repositories:");
            for r in &diff.improved {
                let _ = writeln!(
                    out,
                    "  - `{}`: {} ({}) -> {} ({}) ({:+})",
                    r.relative_path,
                    r.baseline_overall,
                    r.baseline_grade,
                    r.current_overall,
                    r.current_grade,
                    r.delta
                );
            }
        }
        if !diff.added.is_empty() {
            let _ = writeln!(out, "- added repositories: `{}`", diff.added.join("`, `"));
        }
        if !diff.removed.is_empty() {
            let _ = writeln!(
                out,
                "- removed repositories: `{}`",
                diff.removed.join("`, `")
            );
        }
        if !diff.scan_errors.is_empty() {
            let _ = writeln!(
                out,
                "- repositories with scan errors: `{}`",
                diff.scan_errors.join("`, `")
            );
        }
    }
    if !fleet.errors.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "## Partial scan errors ({})", fleet.errors.len());
        for err in &fleet.errors {
            let _ = writeln!(out, "- `{}`: {}", err.relative_path, err.error);
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Repository leaderboard (lowest score first)");
    let _ = writeln!(
        out,
        "| Repository | Grade | Score | Sprawl | Portability | Governance | Base | Harnesses | Top finding |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|");
    for repo in &fleet.repos {
        let sc = &repo.scorecard;
        let harnesses = if repo.harnesses.is_empty() {
            "none".to_owned()
        } else {
            repo.harnesses.join(", ")
        };
        let finding = repo.top_finding.as_deref().unwrap_or("—");
        let governed = if repo.base_managed { "yes" } else { "no" };
        let _ = writeln!(
            out,
            "| `{}` | {} | {}/100 | {} | {} | {} | {governed} | {} | {} |",
            escape_md_cell(&repo.relative_path),
            sc.grade,
            sc.overall,
            sc.sprawl,
            sc.portability,
            sc.governance,
            escape_md_cell(&harnesses),
            escape_md_cell(finding)
        );
    }
    out
}

fn render_fleet_html_report(fleet: &FleetIngestion) -> String {
    let g_color = grade_color(&fleet.grade);
    let harness_pills = if fleet.harness_adoption.is_empty() {
        "<span class=\"pill\">none detected</span>".to_owned()
    } else {
        fleet
            .harness_adoption
            .iter()
            .map(|(h, count)| format!("<span class=\"pill\">{} · {count}</span>", escape_html(h)))
            .collect::<Vec<_>>()
            .join("")
    };

    let grade_pills = ["A", "B", "C", "D", "F"]
        .into_iter()
        .map(|g| {
            let count = fleet.grade_distribution.get(g).copied().unwrap_or(0);
            format!("<span class=\"pill\">Grade {g}: {count}</span>")
        })
        .collect::<Vec<_>>()
        .join("");

    let risks_html = fleet
        .top_risks
        .iter()
        .map(|risk| format!("<li>{}</li>", escape_html(risk)))
        .collect::<Vec<_>>()
        .join("\n");

    let errors_section = if fleet.errors.is_empty() {
        String::new()
    } else {
        let rows = fleet
            .errors
            .iter()
            .map(|e| {
                format!(
                    "<li><code>{}</code>: {}</li>",
                    escape_html(&e.relative_path),
                    escape_html(&e.error)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "<section class=\"card\"><h2>Partial Scan Errors ({})</h2><ul>{rows}</ul></section>",
            fleet.errors.len()
        )
    };

    let baseline_section = if let Some(diff) = &fleet.diff {
        let format_signed = |val: i16| -> String {
            if val > 0 {
                format!("+{val}")
            } else {
                val.to_string()
            }
        };
        let status_badge = if diff.has_regression {
            "<span class=\"badge\" style=\"background:var(--high);\">REGRESSION</span>"
        } else {
            "<span class=\"badge sev-ok\">NO REGRESSION</span>"
        };
        let regressed_items = if diff.regressed.is_empty() {
            "<li>None</li>".to_owned()
        } else {
            diff.regressed
                .iter()
                .map(|r| {
                    format!(
                        "<li><code>{}</code>: {} ({}) &rarr; {} ({}) ({:+})</li>",
                        escape_html(&r.relative_path),
                        r.baseline_overall,
                        escape_html(&r.baseline_grade),
                        r.current_overall,
                        escape_html(&r.current_grade),
                        r.delta
                    )
                })
                .collect::<Vec<_>>()
                .join("")
        };
        let improved_items = if diff.improved.is_empty() {
            "<li>None</li>".to_owned()
        } else {
            diff.improved
                .iter()
                .map(|r| {
                    format!(
                        "<li><code>{}</code>: {} ({}) &rarr; {} ({}) ({:+})</li>",
                        escape_html(&r.relative_path),
                        r.baseline_overall,
                        escape_html(&r.baseline_grade),
                        r.current_overall,
                        escape_html(&r.current_grade),
                        r.delta
                    )
                })
                .collect::<Vec<_>>()
                .join("")
        };
        let overall_color = if diff.overall_delta < 0 {
            "var(--high)"
        } else if diff.overall_delta > 0 {
            "var(--ok)"
        } else {
            "var(--muted)"
        };
        let cov_color = if diff.coverage_delta < 0 {
            "var(--high)"
        } else if diff.coverage_delta > 0 {
            "var(--ok)"
        } else {
            "var(--muted)"
        };
        format!(
            "<section class=\"card\">\
             <div style=\"display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap;\">\
               <h2>Baseline Comparison <code>{}</code></h2>\
               {status_badge}\
             </div>\
             <div class=\"kpi-grid\" style=\"margin:12px 0;\">\
               <div><div class=\"eyebrow\">Overall Delta</div><div class=\"kpi-val\" style=\"color:{overall_color};\">{overall_delta}</div></div>\
               <div><div class=\"eyebrow\">Coverage Delta</div><div class=\"kpi-val\" style=\"color:{cov_color};\">{cov_delta}%</div></div>\
               <div><div class=\"eyebrow\">Regressed</div><div class=\"kpi-val\">{reg_n}</div></div>\
               <div><div class=\"eyebrow\">Improved</div><div class=\"kpi-val\">{imp_n}</div></div>\
             </div>\
             <div style=\"display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:16px;\">\
               <div><strong>Regressed Repositories ({reg_n})</strong><ul>{regressed_items}</ul></div>\
               <div><strong>Improved Repositories ({imp_n})</strong><ul>{improved_items}</ul></div>\
             </div>\
             <p class=\"muted\" style=\"margin-top:10px;\">Added: {add_n} · Removed: {rem_n} · Unchanged: {unch_n}</p>\
             </section>",
            escape_html(&diff.baseline_path),
            status_badge = status_badge,
            overall_color = overall_color,
            overall_delta = format_signed(diff.overall_delta),
            cov_color = cov_color,
            cov_delta = format_signed(diff.coverage_delta),
            reg_n = diff.regressed.len(),
            imp_n = diff.improved.len(),
            regressed_items = regressed_items,
            improved_items = improved_items,
            add_n = diff.added.len(),
            rem_n = diff.removed.len(),
            unch_n = diff.unchanged_count,
        )
    } else {
        String::new()
    };

    let repo_rows = fleet
        .repos
        .iter()
        .map(|repo| {
            let sc = &repo.scorecard;
            let row_color = grade_color(&sc.grade);
            let harnesses = if repo.harnesses.is_empty() {
                "none".to_owned()
            } else {
                repo.harnesses.join(", ")
            };
            let base_badge = if repo.base_managed {
                "<span class=\"badge sev-ok\">Managed</span>"
            } else {
                "<span class=\"badge sev-med\">Ungoverned</span>"
            };
            let finding = repo
                .top_finding
                .as_deref()
                .unwrap_or("Canonical controls active");
            format!(
                "<tr data-governed=\"{gov}\" data-score=\"{score}\" data-grade=\"{grade_attr}\" data-search=\"{search}\">\
                 <td><code>{path}</code></td>\
                 <td><span class=\"badge\" style=\"background:{row_color};\">{grade}</span></td>\
                 <td><strong>{score}</strong>/100</td>\
                 <td>{sprawl}</td>\
                 <td>{portability}</td>\
                 <td>{governance}</td>\
                 <td>{base_badge}</td>\
                 <td>{harnesses}</td>\
                 <td>{finding}</td>\
                 </tr>",
                gov = if repo.base_managed { "true" } else { "false" },
                score = sc.overall,
                grade_attr = escape_html(&sc.grade),
                search = escape_html(&format!(
                    "{} {} {} {}",
                    repo.relative_path, repo.name, harnesses, finding
                ))
                .to_lowercase(),
                path = escape_html(&repo.relative_path),
                row_color = row_color,
                grade = escape_html(&sc.grade),
                sprawl = sc.sprawl,
                portability = sc.portability,
                governance = sc.governance,
                base_badge = base_badge,
                harnesses = escape_html(&harnesses),
                finding = escape_html(finding),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Base Fleet Governance Scorecard — {root}</title>
  <style>
    :root {{
      --bg: #0b0f17; --card: #121826; --border: #222b3d; --fg: #e6edf7; --muted: #94a3b8;
      --accent: #38bdf8; --ok: #16a34a; --med: #d97706; --high: #dc2626;
    }}
    @media (prefers-color-scheme: light) {{
      :root {{
        --bg: #f8fafc; --card: #ffffff; --border: #e2e8f0; --fg: #0f172a; --muted: #475569;
        --accent: #0284c7;
      }}
    }}
    @media print {{
      body {{ background: #fff; color: #0f172a; padding: 12px; }}
      .card {{ border-color: #cbd5e1; break-inside: avoid; }}
      .controls {{ display: none !important; }}
    }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; padding: 32px 20px; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.5; }}
    .wrap {{ max-width: 1120px; margin: 0 auto; display: grid; gap: 20px; }}
    .card {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 20px 24px; min-width: 0; }}
    .hero {{ display: flex; justify-content: space-between; align-items: center; gap: 20px; flex-wrap: wrap; }}
    .grade {{ width: 92px; height: 92px; border-radius: 16px; background: {g_color}; color: #fff; display: flex; flex-direction: column; align-items: center; justify-content: center; font-weight: 700; flex-shrink: 0; }}
    .grade-letter {{ font-size: 38px; line-height: 1; }}
    .grade-score {{ font-size: 13px; opacity: 0.92; margin-top: 4px; }}
    .eyebrow {{ font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--accent); font-weight: 600; }}
    h1 {{ margin: 4px 0 8px; font-size: 22px; }}
    h2 {{ margin: 0 0 12px; font-size: 16px; }}
    .muted {{ color: var(--muted); font-size: 13px; }}
    .pills {{ display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }}
    .pill {{ background: rgba(56, 189, 248, 0.14); border: 1px solid rgba(56, 189, 248, 0.35); color: var(--accent); padding: 2px 10px; border-radius: 999px; font-size: 12px; font-weight: 600; }}
    .kpi-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 14px; }}
    .kpi-val {{ font-size: 28px; font-weight: 700; margin: 4px 0; }}
    .grid3 {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 16px; }}
    .metric-head {{ display: flex; justify-content: space-between; font-size: 14px; font-weight: 600; margin-bottom: 8px; }}
    .bar {{ height: 10px; background: var(--border); border-radius: 999px; overflow: hidden; }}
    .bar > div {{ height: 100%; border-radius: 999px; }}
    ul {{ margin: 0; padding-left: 18px; display: grid; gap: 8px; font-size: 14px; }}
    .badge {{ font-size: 11px; text-transform: uppercase; font-weight: 700; padding: 2px 8px; border-radius: 6px; color: #fff; display: inline-block; }}
    .sev-med {{ background: var(--med); }}
    .sev-ok {{ background: var(--ok); }}
    .controls {{ display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin-bottom: 14px; }}
    .btn {{ background: transparent; border: 1px solid var(--border); color: var(--fg); padding: 6px 12px; border-radius: 8px; font-size: 12px; font-weight: 600; cursor: pointer; }}
    .btn.active {{ border-color: var(--accent); color: var(--accent); background: rgba(56, 189, 248, 0.12); }}
    .search {{ margin-left: auto; min-width: min(220px, 100%); padding: 6px 10px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg); color: var(--fg); font-size: 13px; }}
    .table-wrap {{ width: 100%; overflow-x: auto; }}
    table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
    th, td {{ text-align: left; padding: 9px 10px; border-bottom: 1px solid var(--border); vertical-align: top; }}
    th {{ color: var(--muted); font-weight: 600; font-size: 11px; text-transform: uppercase; }}
    code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }}
  </style>
</head>
<body>
  <main class="wrap">
    <section class="card hero">
      <div>
        <div class="eyebrow">Base Executive Fleet Governance Audit · Verified {verified}</div>
        <h1>{root}</h1>
        <div class="muted">{repo_count} repositories audited · {agents} agents · {skills} skills · {commands} pipelines · {policies} policies · score range {min_overall}..={max_overall}</div>
        <div class="pills">{harness_pills}</div>
        <div class="pills">{grade_pills}</div>
      </div>
      <div class="grade">
        <div class="grade-letter">{grade}</div>
        <div class="grade-score">{avg_overall}/100</div>
      </div>
    </section>

    <section class="kpi-grid">
      <div class="card"><div class="eyebrow">Base Coverage</div><div class="kpi-val">{coverage_pct}%</div><div class="muted">{governed} of {repo_count} governed</div></div>
      <div class="card"><div class="eyebrow">Ungoverned Repos</div><div class="kpi-val">{ungoverned}</div><div class="muted">Missing verified .base/base.toml</div></div>
      <div class="card"><div class="eyebrow">Sprawl Signals</div><div class="kpi-val">{clusters}</div><div class="muted">Duplicate agent clusters</div></div>
      <div class="card"><div class="eyebrow">Lifecycle Hooks</div><div class="kpi-val">{policies}</div><div class="muted">Active guard &amp; gate hooks</div></div>
    </section>

    <section class="grid3">
      <div class="card">
        <div class="metric-head"><span>Fleet Sprawl Control</span><span>{avg_sprawl}/100</span></div>
        <div class="bar"><div style="width:{avg_sprawl}%;background:{sprawl_color};"></div></div>
      </div>
      <div class="card">
        <div class="metric-head"><span>Fleet Portability</span><span>{avg_port}/100</span></div>
        <div class="bar"><div style="width:{avg_port}%;background:{port_color};"></div></div>
      </div>
      <div class="card">
        <div class="metric-head"><span>Fleet Governance</span><span>{avg_gov}/100</span></div>
        <div class="bar"><div style="width:{avg_gov}%;background:{gov_color};"></div></div>
      </div>
    </section>

    <section class="card">
      <h2>Top Organization Risks</h2>
      <ul>{risks_html}</ul>
    </section>
    {errors_section}
    {baseline_section}

    <section class="card">
      <h2>Repository Leaderboard <span id="fleet-match-count" class="muted">({repo_count} of {repo_count})</span></h2>
      <div class="controls">
        <button type="button" class="btn active" data-filter="all">All ({repo_count})</button>
        <button type="button" class="btn" data-filter="ungoverned">Ungoverned ({ungoverned})</button>
        <button type="button" class="btn" data-filter="risk">At Risk (&lt;70)</button>
        <button type="button" class="btn" data-filter="grade-a">Grade A</button>
        <input type="search" id="fleet-search" class="search" placeholder="Filter repo, harness, or finding..." />
      </div>
      <div class="table-wrap"><table>
        <thead><tr><th>Repository</th><th>Grade</th><th>Score</th><th>Sprawl</th><th>Portability</th><th>Governance</th><th>Status</th><th>Harnesses</th><th>Primary Finding</th></tr></thead>
        <tbody id="fleet-body">{repo_rows}</tbody>
      </table></div>
      <p id="fleet-empty" class="muted" style="display:none;margin-top:12px;">No repositories match the current filter.</p>
    </section>
  </main>
  <script>
    (function () {{
      var activeFilter = 'all';
      var query = '';
      var buttons = document.querySelectorAll('.controls .btn');
      var search = document.getElementById('fleet-search');
      var rows = document.querySelectorAll('#fleet-body tr');
      var countEl = document.getElementById('fleet-match-count');
      var emptyEl = document.getElementById('fleet-empty');
      function apply() {{
        var shown = 0;
        for (var i = 0; i < rows.length; i++) {{
          var r = rows[i];
          var score = parseInt(r.getAttribute('data-score') || '0', 10);
          var gov = r.getAttribute('data-governed') === 'true';
          var grade = r.getAttribute('data-grade') || '';
          var hay = r.getAttribute('data-search') || '';
          var okFilter = activeFilter === 'all'
            || (activeFilter === 'ungoverned' && !gov)
            || (activeFilter === 'risk' && score < 70)
            || (activeFilter === 'grade-a' && grade === 'A');
          var okQuery = !query || hay.indexOf(query) !== -1;
          var visible = okFilter && okQuery;
          r.style.display = visible ? '' : 'none';
          if (visible) shown++;
        }}
        if (countEl) countEl.textContent = '(' + shown + ' of ' + rows.length + ')';
        if (emptyEl) emptyEl.style.display = shown === 0 ? '' : 'none';
      }}
      buttons.forEach(function (btn) {{
        btn.addEventListener('click', function () {{
          buttons.forEach(function (b) {{ b.classList.remove('active'); }});
          btn.classList.add('active');
          activeFilter = btn.getAttribute('data-filter') || 'all';
          apply();
        }});
      }});
      if (search) {{
        search.addEventListener('input', function () {{
          query = (search.value || '').trim().toLowerCase();
          apply();
        }});
      }}
    }})();
  </script>
</body>
</html>
"#,
        root = escape_html(&fleet.root),
        verified = escape_html(&fleet.format_verified),
        repo_count = fleet.repo_count,
        agents = fleet.total_agents,
        skills = fleet.total_skills,
        commands = fleet.total_commands,
        policies = fleet.total_policies,
        min_overall = fleet.min_overall,
        max_overall = fleet.max_overall,
        harness_pills = harness_pills,
        grade_pills = grade_pills,
        g_color = g_color,
        grade = escape_html(&fleet.grade),
        avg_overall = fleet.average_overall,
        coverage_pct = fleet.coverage_pct,
        governed = fleet.governed_count,
        ungoverned = fleet.ungoverned_count,
        clusters = fleet.total_clusters,
        avg_sprawl = fleet.average_sprawl,
        avg_port = fleet.average_portability,
        avg_gov = fleet.average_governance,
        sprawl_color = score_color(fleet.average_sprawl),
        port_color = score_color(fleet.average_portability),
        gov_color = score_color(fleet.average_governance),
        risks_html = risks_html,
        errors_section = errors_section,
        baseline_section = baseline_section,
        repo_rows = repo_rows,
    )
}

fn truncate(text: &str, max: usize) -> String {
    let text = text.trim().replace('\n', " ");
    if text.chars().count() <= max {
        text
    } else {
        let cut: String = text.chars().take(max).collect();
        format!("{cut}…")
    }
}
