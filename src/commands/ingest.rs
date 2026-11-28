use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::Utc;

use crate::cli::IngestArgs;
use crate::ingest::{self, CanonKind, Category, Ingestion};

use super::{print_json, validate_run_slug};

pub fn run(project_root: Option<&Path>, args: IngestArgs, json: bool) -> Result<()> {
    let ingestion = ingest::ingest(&args.path)?;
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
        if let Some(parent) = report_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let is_html = report_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"));
        let content = if is_html {
            render_html_report(&ingestion)
        } else {
            report.clone()
        };
        fs::write(report_path, content.as_bytes())
            .with_context(|| format!("cannot write {}", report_path.display()))?;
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
    out
}

fn render_html_report(ingestion: &Ingestion) -> String {
    let sc = &ingestion.scorecard;
    let s = &ingestion.summary;
    let grade_color = match sc.grade.as_str() {
        "A" => "#16a34a",
        "B" => "#2563eb",
        "C" => "#d97706",
        "D" => "#ea580c",
        _ => "#dc2626",
    };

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
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; padding: 32px 20px; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.5; }}
    .wrap {{ max-width: 960px; margin: 0 auto; display: grid; gap: 20px; }}
    .card {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 20px 24px; }}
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
      <table>
        <thead><tr><th>Name</th><th>Canon Target</th><th>Fidelity</th><th>Source</th></tr></thead>
        <tbody>{defs_rows}</tbody>
      </table>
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
        grade_color = grade_color,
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
        defs_rows = defs_rows,
        improvements_html = improvements_html,
    )
}

fn score_color(score: u8) -> &'static str {
    if score >= 80 {
        "#16a34a"
    } else if score >= 60 {
        "#d97706"
    } else {
        "#dc2626"
    }
}

fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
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

fn truncate(text: &str, max: usize) -> String {
    let text = text.trim().replace('\n', " ");
    if text.chars().count() <= max {
        text
    } else {
        let cut: String = text.chars().take(max).collect();
        format!("{cut}…")
    }
}
