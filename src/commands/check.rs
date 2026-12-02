use std::env;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::canon::Layer;
use crate::cli::{CheckArgs, ExpectedDecision};
use crate::config::{Config, McpAccessMode, Target};
use crate::render::{
    agent_path, enforcement, policy_fidelity, skill_path, target_intercepts_pre_tool,
};

use super::hook::evaluate_pre_tool;
use super::{load_project, print_json};

#[derive(Debug, Serialize)]
struct CheckReport {
    valid: bool,
    packs: Vec<PackSummary>,
    rules: usize,
    agents: usize,
    skills: usize,
    stages: usize,
    pipelines: usize,
    policies: usize,
    verifiers: usize,
    knowledge: usize,
    overrides: Vec<OverrideRow>,
    enforcement: Vec<EnforcementRow>,
    surfaces: Vec<SurfaceRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    security: Option<SecurityReport>,
    context_budget: ContextBudgetReport,
    warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ContextBudgetReport {
    max_always_on_tokens: usize,
    global_rules: usize,
    scoped_rules: usize,
    targets: Vec<TargetContextBudget>,
}

#[derive(Debug, Serialize)]
struct TargetContextBudget {
    target: String,
    root_file: &'static str,
    bytes: usize,
    estimated_tokens: usize,
    within_budget: bool,
}

#[derive(Debug, Serialize)]
struct SecurityReport {
    protected_paths: Vec<String>,
    deny_read_paths: Vec<String>,
    deny_commands: Vec<String>,
    mcp: Vec<SecurityMcpRow>,
    target_coverage: Vec<SecurityCoverageRow>,
}

#[derive(Debug, Serialize)]
struct SecurityMcpRow {
    server: String,
    mode: &'static str,
    allow_tools: Vec<String>,
    deny_tools: Vec<String>,
}

#[derive(Debug, Serialize)]
struct SecurityCoverageRow {
    target: String,
    coverage: &'static str,
}

#[derive(Debug, Serialize)]
struct SimulationReport {
    tool: String,
    overall_allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<&'static str>,
    expectation_met: bool,
    targets: Vec<SimulationTargetRow>,
}

#[derive(Debug, Serialize)]
struct SimulationTargetRow {
    target: String,
    intercepted: bool,
    decision: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Debug, Serialize)]
struct PackSummary {
    id: String,
    version: String,
    files: usize,
}

#[derive(Debug, Serialize)]
struct EnforcementRow {
    gate: String,
    kind: String,
    target: String,
    fidelity: &'static str,
    profile: &'static str,
    scope: &'static str,
    prerequisite: &'static str,
}

#[derive(Debug, Serialize)]
struct SurfaceRow {
    kind: &'static str,
    id: String,
    target: String,
    fidelity: &'static str,
    profile: &'static str,
    scope: &'static str,
    output: String,
}

#[derive(Debug, Serialize)]
struct OverrideRow {
    kind: &'static str,
    id: String,
    replaced: String,
    winner: String,
}

pub fn run(project_root: &Path, args: CheckArgs, json: bool) -> Result<()> {
    let (config, canon) = load_project(project_root)?;
    super::work::validate(project_root)?;
    if let Some(simulate) = &args.simulate {
        return run_simulation(project_root, &config, simulate, args.expect, json);
    }
    let hook_runtime = hook_runtime_on_path(config.requires_base.as_deref());
    let mut rows = Vec::new();
    let mut surfaces = Vec::new();
    let mut warnings = Vec::new();
    if config.requires_base.is_none() {
        warnings.push(
            "project does not declare `requires-base`; runtime compatibility is not reproducible across the team"
                .to_owned(),
        );
    }
    for gate in &config.gates {
        for target in &config.targets {
            let mut fidelity = enforcement(gate, *target);
            if matches!(fidelity, "native-hook" | "hybrid-hook" | "partial-hook")
                && !hook_runtime.ready
            {
                fidelity = "assisted";
                warnings.push(format!(
                    "Base hook runtime is unavailable on PATH ({}), so the {} lifecycle hook for `{}` cannot run; install a compatible Base in the agent environment to restore native-hook fidelity.",
                    hook_runtime.reason, target, gate.id
                ));
            }
            let (profile, scope, prerequisite) = hook_profile(*target);
            rows.push(EnforcementRow {
                gate: gate.id.clone(),
                kind: gate.kind.to_string(),
                target: target.to_string(),
                fidelity,
                profile,
                scope,
                prerequisite,
            });
        }
    }

    for agent in canon
        .agents
        .values()
        .filter(|item| item.source.repo_resident())
    {
        for target in &config.targets {
            surfaces.push(SurfaceRow {
                kind: "agent",
                id: agent.meta.id.clone(),
                target: target.to_string(),
                fidelity: if matches!(*target, Target::Antigravity | Target::Dsh) {
                    "advisory"
                } else {
                    "native"
                },
                profile: agent_profile(*target),
                scope: agent_scope(*target),
                output: agent_path(&agent.meta.id, *target),
            });
        }
    }
    for skill in canon
        .skills
        .values()
        .filter(|item| item.source.repo_resident())
    {
        for target in &config.targets {
            surfaces.push(SurfaceRow {
                kind: "skill",
                id: skill.meta.id.clone(),
                target: target.to_string(),
                fidelity: "native",
                profile: skill_profile(*target),
                scope: skill_scope(*target),
                output: skill_path(&skill.meta.id, *target),
            });
        }
    }
    for pipeline in canon
        .pipelines
        .values()
        .filter(|item| item.source.repo_resident())
    {
        for target in &config.targets {
            match target {
                Target::Claude => surfaces.push(SurfaceRow {
                    kind: "pipeline",
                    id: pipeline.meta.id.clone(),
                    target: target.to_string(),
                    fidelity: "native",
                    profile: "claude-skill",
                    scope: "claude-code",
                    output: format!(".claude/skills/{}/SKILL.md", pipeline.meta.id),
                }),
                Target::Codex => surfaces.push(SurfaceRow {
                    kind: "pipeline",
                    id: pipeline.meta.id.clone(),
                    target: target.to_string(),
                    fidelity: "native",
                    profile: "agent-skill",
                    scope: "codex",
                    output: format!(".agents/skills/{}/SKILL.md", pipeline.meta.id),
                }),
                Target::Copilot => {
                    surfaces.push(SurfaceRow {
                        kind: "pipeline",
                        id: pipeline.meta.id.clone(),
                        target: target.to_string(),
                        fidelity: "native",
                        profile: "agent-skill",
                        scope: "copilot-cli-cloud",
                        output: format!(".agents/skills/{}/SKILL.md", pipeline.meta.id),
                    });
                    surfaces.push(SurfaceRow {
                        kind: "pipeline",
                        id: pipeline.meta.id.clone(),
                        target: target.to_string(),
                        fidelity: "native",
                        profile: "vscode-prompt-file",
                        scope: "vscode-only",
                        output: format!(".github/prompts/{}.prompt.md", pipeline.meta.id),
                    });
                }
                Target::Cursor => surfaces.push(SurfaceRow {
                    kind: "pipeline",
                    id: pipeline.meta.id.clone(),
                    target: target.to_string(),
                    fidelity: "native",
                    profile: "cursor-skill",
                    scope: "cursor",
                    output: format!(".cursor/skills/{}/SKILL.md", pipeline.meta.id),
                }),
                Target::Gemini => surfaces.push(SurfaceRow {
                    kind: "pipeline",
                    id: pipeline.meta.id.clone(),
                    target: target.to_string(),
                    fidelity: "native",
                    profile: "agent-skill",
                    scope: "gemini-cli",
                    output: format!(".agents/skills/{}/SKILL.md", pipeline.meta.id),
                }),
                Target::Antigravity => surfaces.push(SurfaceRow {
                    kind: "pipeline",
                    id: pipeline.meta.id.clone(),
                    target: target.to_string(),
                    fidelity: "native",
                    profile: "agent-skill",
                    scope: "antigravity",
                    output: format!(".agents/skills/{}/SKILL.md", pipeline.meta.id),
                }),
                Target::Dsh => surfaces.push(SurfaceRow {
                    kind: "pipeline",
                    id: pipeline.meta.id.clone(),
                    target: target.to_string(),
                    fidelity: "native",
                    profile: "agent-skill",
                    scope: "dsh-runtime",
                    output: format!(".agents/skills/{}/SKILL.md", pipeline.meta.id),
                }),
            }
        }
    }
    for policy in canon
        .policies
        .values()
        .filter(|item| item.source.repo_resident())
    {
        for target in &config.targets {
            let mut fidelity = policy_fidelity(policy, *target);
            if matches!(fidelity, "native-hook" | "partial-hook") && !hook_runtime.ready {
                fidelity = "assisted";
            }
            if policy_fidelity(policy, *target) == "partial-hook" {
                let reason = match target {
                    Target::Codex => {
                        "Codex does not invoke hooks for every hosted tool; use Bash, apply_patch, or mcp__ matchers"
                    }
                    Target::Claude | Target::Copilot => {
                        "one or more match-tools entries are outside Base's verified portable alias set"
                    }
                    Target::Cursor => {
                        "Cursor hooks cover shell execution via beforeShellExecution/afterShellExecution; non-shell tool matchers retain prose fallback"
                    }
                    Target::Gemini => {
                        "one or more match-tools entries are outside Base's verified Gemini CLI tool alias set"
                    }
                    Target::Antigravity => {
                        "one or more match-tools entries are outside Base's verified Antigravity tool alias set"
                    }
                    Target::Dsh => {
                        "DSH has no harness-native lifecycle hook surface in this adapter; policies remain prose"
                    }
                };
                warnings.push(format!(
                    "policy `{}` has partial {} tool-event coverage: {reason}",
                    policy.meta.id, target
                ));
            }
            let (profile, scope, _) = hook_profile(*target);
            surfaces.push(SurfaceRow {
                kind: "policy",
                id: policy.meta.id.clone(),
                target: target.to_string(),
                fidelity,
                profile,
                scope,
                output: match target {
                    Target::Claude => ".claude/settings.json".to_owned(),
                    Target::Codex if fidelity != "assisted" => ".codex/hooks.json".to_owned(),
                    Target::Codex => "AGENTS.md (assisted contract)".to_owned(),
                    Target::Copilot => ".github/hooks/base.json".to_owned(),
                    Target::Cursor => ".cursor/hooks.json".to_owned(),
                    Target::Gemini => ".gemini/settings.json".to_owned(),
                    Target::Antigravity if fidelity != "assisted" => {
                        ".agents/hooks.json".to_owned()
                    }
                    Target::Antigravity => "AGENTS.md (assisted contract)".to_owned(),
                    Target::Dsh => "AGENTS.md (assisted contract)".to_owned(),
                },
            });
        }
    }
    for suite in canon
        .verifiers
        .values()
        .filter(|item| item.source.repo_resident())
    {
        for target in &config.targets {
            surfaces.push(SurfaceRow {
                kind: "verifier",
                id: suite.meta.id.clone(),
                target: target.to_string(),
                fidelity: "assisted",
                profile: "base-cli",
                scope: "repository",
                output: format!("base verify {}", suite.meta.id),
            });
        }
    }
    for rule in canon
        .rules
        .values()
        .filter(|item| item.source.repo_resident() && !item.meta.paths.is_empty())
    {
        for target in &config.targets {
            let profile = crate::capability::adapter_profile(*target);
            let native =
                profile.rule_scoping == crate::capability::RuleScopingSupport::NativePathScoped;
            surfaces.push(SurfaceRow {
                kind: "rule",
                id: rule.meta.id.clone(),
                target: target.to_string(),
                fidelity: if native { "native" } else { "advisory" },
                profile: if native {
                    "path-scoped-rule"
                } else {
                    "inline-scoped"
                },
                scope: "matching-paths",
                output: crate::capability::scoped_rule_path(&rule.meta.id, *target),
            });
        }
    }
    if !config.mcp.is_empty() {
        for server in config.mcp.keys() {
            for target in &config.targets {
                let output = crate::capability::mcp_output_path(*target);
                surfaces.push(SurfaceRow {
                    kind: "mcp",
                    id: server.clone(),
                    target: target.to_string(),
                    fidelity: if output.is_some() {
                        "native"
                    } else {
                        "advisory"
                    },
                    profile: "mcp-config",
                    scope: "repository",
                    output: output
                        .unwrap_or(
                            crate::capability::adapter_profile(*target).root_instruction_file,
                        )
                        .to_owned(),
                });
            }
        }
    }
    if config.security.sandbox.is_some() {
        for target in &config.targets {
            let (fidelity, output) = crate::capability::sandbox_fidelity(*target);
            surfaces.push(SurfaceRow {
                kind: "sandbox",
                id: "default".to_owned(),
                target: target.to_string(),
                fidelity,
                profile: "sandbox-posture",
                scope: "repository",
                output: output.to_owned(),
            });
        }
    }

    let mut warn_global_only = |kind: &str, id: &str, adopt_path: &str, usable: &str| {
        warnings.push(format!(
            "global-only {kind} `{id}` {usable}; copy it into `{adopt_path}` or install its versioned pack to adopt it in this project"
        ));
    };
    for (id, rule) in &canon.rules {
        if rule.source.layer == Layer::Global {
            warn_global_only("rule", id, ".base/canon/rules/", "is not rendered");
        }
    }
    for (id, agent) in &canon.agents {
        if agent.source.layer == Layer::Global {
            warn_global_only("agent", id, ".base/canon/agents/", "is not rendered");
        }
    }
    for (id, skill) in &canon.skills {
        if skill.source.layer == Layer::Global {
            warn_global_only("skill", id, ".base/canon/skills/", "is not rendered");
        }
    }
    for (id, stage) in &canon.stages {
        if stage.source.layer == Layer::Global {
            warn_global_only(
                "stage",
                id,
                ".base/canon/pipelines/stages/",
                "is not usable by repository pipelines",
            );
        }
    }
    for (id, pipeline) in &canon.pipelines {
        if pipeline.source.layer == Layer::Global {
            warn_global_only("pipeline", id, ".base/canon/pipelines/", "is not rendered");
        }
    }
    for (id, policy) in &canon.policies {
        if policy.source.layer == Layer::Global {
            warn_global_only("policy", id, ".base/canon/policies/", "is not bound");
        }
    }
    for (id, verifier) in &canon.verifiers {
        if verifier.source.layer == Layer::Global {
            warn_global_only(
                "verifier",
                id,
                ".base/canon/verifiers/",
                "cannot be executed by this project",
            );
        }
    }
    for (path, entry) in &canon.knowledge {
        if entry.source.layer == Layer::Global {
            warn_global_only(
                "knowledge",
                path,
                ".base/canon/knowledge/",
                "is not rendered",
            );
        }
    }

    let security = (!config.security.is_empty()).then(|| {
        if config.targets.contains(&Target::Cursor)
            && (config.security.has_file_write_guards()
                || config.security.has_file_read_guards()
                || !config.security.mcp.is_empty())
        {
            warnings.push(
                "Cursor `beforeShellExecution` covers `security.deny-commands` and shell file access; non-shell file reads/writes and MCP calls rely on `.cursor/rules/base.mdc`."
                    .to_owned(),
            );
        }
        build_security_report(&config)
    });

    let max_always_on_tokens = config.context.effective_max_tokens();
    let global_rules = canon
        .rules
        .values()
        .filter(|r| r.source.repo_resident() && r.meta.paths.is_empty())
        .count();
    let scoped_rules = canon
        .rules
        .values()
        .filter(|r| r.source.repo_resident() && !r.meta.paths.is_empty())
        .count();
    let mut budget_targets = Vec::new();
    for target in &config.targets {
        let profile = crate::capability::adapter_profile(*target);
        let text = crate::render::render_root_instructions_for_budget(&canon, &config, *target);
        let bytes = text.len();
        let estimated_tokens = crate::capability::estimate_tokens(&text);
        let within_budget = estimated_tokens <= max_always_on_tokens;
        if !within_budget {
            warnings.push(format!(
                "always-on context budget exceeded for {} ({}): ~{estimated_tokens} tokens > {max_always_on_tokens} limit; move topic-specific rules to path-scoped `paths:` rules or raise `[context].max-always-on-tokens`",
                target, profile.root_instruction_file
            ));
        }
        budget_targets.push(TargetContextBudget {
            target: target.to_string(),
            root_file: profile.root_instruction_file,
            bytes,
            estimated_tokens,
            within_budget,
        });
    }
    let context_budget = ContextBudgetReport {
        max_always_on_tokens,
        global_rules,
        scoped_rules,
        targets: budget_targets,
    };

    let report = CheckReport {
        valid: true,
        packs: config
            .packs
            .iter()
            .map(|pack| PackSummary {
                id: pack.id.clone(),
                version: pack.version.clone(),
                files: pack.files.len(),
            })
            .collect(),
        rules: canon.rules.len(),
        agents: canon.agents.len(),
        skills: canon.skills.len(),
        stages: canon.stages.len(),
        pipelines: canon.pipelines.len(),
        policies: canon.policies.len(),
        verifiers: canon.verifiers.len(),
        knowledge: canon.knowledge.len(),
        overrides: canon
            .overrides
            .iter()
            .map(|item| OverrideRow {
                kind: item.kind,
                id: item.id.clone(),
                replaced: source_label(&item.replaced),
                winner: source_label(&item.winner),
            })
            .collect(),
        enforcement: rows,
        surfaces,
        security,
        context_budget,
        warnings,
    };
    if json {
        return print_json(&report);
    }

    println!(
        "canon valid: {} packs, {} rules, {} agents, {} skills, {} stages, {} pipelines, {} policies, {} verifiers, {} knowledge entries",
        report.packs.len(),
        report.rules,
        report.agents,
        report.skills,
        report.stages,
        report.pipelines,
        report.policies,
        report.verifiers,
        report.knowledge
    );
    if !report.overrides.is_empty() {
        println!();
        println!("{:<10} {:<24} {:<20} WINNER", "KIND", "ID", "REPLACED");
        for row in &report.overrides {
            println!(
                "{:<10} {:<24} {:<20} {}",
                row.kind, row.id, row.replaced, row.winner
            );
        }
    }
    println!();
    println!(
        "{:<29} {:<17} {:<9} {:<12} {:<20} SCOPE",
        "GATE", "KIND", "TARGET", "FIDELITY", "PROFILE"
    );
    for row in &report.enforcement {
        println!(
            "{:<29} {:<17} {:<9} {:<12} {:<20} {}",
            row.gate, row.kind, row.target, row.fidelity, row.profile, row.scope
        );
        println!("  prerequisite: {}", row.prerequisite);
    }
    if let Some(sec) = &report.security {
        println!();
        println!(
            "SECURITY POLICY: {} protected-paths, {} deny-read-paths, {} deny-commands, {} mcp policies",
            sec.protected_paths.len(),
            sec.deny_read_paths.len(),
            sec.deny_commands.len(),
            sec.mcp.len()
        );
        for cov in &sec.target_coverage {
            println!("  {:<12} {}", cov.target, cov.coverage);
        }
    }
    if !report.surfaces.is_empty() {
        println!();
        println!(
            "{:<10} {:<24} {:<9} {:<12} {:<20} {:<20} OUTPUT",
            "KIND", "ID", "TARGET", "FIDELITY", "PROFILE", "SCOPE"
        );
        for row in &report.surfaces {
            println!(
                "{:<10} {:<24} {:<9} {:<12} {:<20} {:<20} {}",
                row.kind, row.id, row.target, row.fidelity, row.profile, row.scope, row.output
            );
        }
    }
    println!();
    println!(
        "CONTEXT BUDGET: limit {} tokens ({} global rule(s), {} path-scoped rule(s))",
        report.context_budget.max_always_on_tokens,
        report.context_budget.global_rules,
        report.context_budget.scoped_rules
    );
    for row in &report.context_budget.targets {
        let status = if row.within_budget {
            "ok"
        } else {
            "over-budget"
        };
        println!(
            "  {:<12} {:<32} ~{:>5} tokens ({} B) [{}]",
            row.target, row.root_file, row.estimated_tokens, row.bytes, status
        );
    }
    for warning in &report.warnings {
        println!();
        println!("warning: {warning}");
    }
    print_notes(&config);
    Ok(())
}

fn build_security_report(config: &Config) -> SecurityReport {
    let sec = &config.security;
    let mcp = sec
        .mcp
        .iter()
        .map(|(server, policy)| SecurityMcpRow {
            server: server.clone(),
            mode: match policy.mode {
                McpAccessMode::Unrestricted => "unrestricted",
                McpAccessMode::ReadOnly => "read-only",
                McpAccessMode::Allowlist => "allowlist",
            },
            allow_tools: policy.allow_tools.clone(),
            deny_tools: policy.deny_tools.clone(),
        })
        .collect();
    let target_coverage = config
        .targets
        .iter()
        .map(|target| SecurityCoverageRow {
            target: target.to_string(),
            coverage: match target {
                Target::Claude | Target::Gemini | Target::Antigravity => {
                    "full-hooks (shell, file reads/writes, and MCP matchers)"
                }
                Target::Codex => {
                    "partial-hooks (shell, apply_patch, and MCP matchers; file-read hooks depend on host support)"
                }
                Target::Copilot => {
                    "partial-hooks (shell, file reads/writes, and github-mcp-server-* matchers; non-GitHub MCP namespaces vary)"
                }
                Target::Cursor => {
                    "shell-only (beforeShellExecution covers deny-commands and shell file access)"
                }
                Target::Dsh => {
                    "prose-only (no harness-native lifecycle hook surface in this adapter)"
                }
            },
        })
        .collect();
    SecurityReport {
        protected_paths: sec.protected_paths.clone(),
        deny_read_paths: sec.deny_read_paths.clone(),
        deny_commands: sec.deny_commands.iter().map(|c| c.join(" ")).collect(),
        mcp,
        target_coverage,
    }
}

fn load_simulation_payload(project_root: &Path, spec: &str) -> Result<serde_json::Value> {
    let raw = if spec == "-" {
        let mut buffer = String::new();
        std::io::stdin()
            .take(1024 * 1024)
            .read_to_string(&mut buffer)
            .context("cannot read simulation JSON from stdin")?;
        buffer
    } else if spec.trim_start().starts_with('{') {
        spec.to_owned()
    } else {
        let path = Path::new(spec);
        if path.is_absolute() {
            std::fs::read_to_string(path)
                .with_context(|| format!("cannot read simulation JSON from {}", path.display()))?
        } else {
            let joined = project_root.join(path);
            if joined.is_file() {
                crate::integrity::read_to_string_no_link(&joined)?
            } else {
                std::fs::read_to_string(path).with_context(|| {
                    format!(
                        "simulation payload `{spec}` is neither inline JSON nor a readable file"
                    )
                })?
            }
        }
    };
    serde_json::from_str(&raw).context("invalid simulation payload JSON")
}

fn normalize_simulation_event(
    value: serde_json::Value,
) -> Result<(String, String, serde_json::Value)> {
    if let Some(name) = value.pointer("/toolCall/name").and_then(|v| v.as_str()) {
        let raw_tool = name.to_owned();
        let canonical = if name.eq_ignore_ascii_case("call_mcp_tool") {
            let args = value
                .pointer("/toolCall/args")
                .unwrap_or(&serde_json::Value::Null);
            let server = args
                .get("ServerName")
                .or_else(|| args.get("serverName"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let tool = args
                .get("ToolName")
                .or_else(|| args.get("toolName"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            format!("mcp__{server}__{tool}")
        } else {
            raw_tool.clone()
        };
        return Ok((raw_tool, canonical, value));
    }
    if let Some(name) = value.get("tool_name").and_then(|v| v.as_str()) {
        let tool = name.to_owned();
        return Ok((tool.clone(), tool, value));
    }
    if let Some(name) = value.get("tool").and_then(|v| v.as_str()) {
        let name = name.to_owned();
        let input = if let Some(explicit) = value.get("input").or_else(|| value.get("args")) {
            explicit.clone()
        } else {
            let mut map = serde_json::Map::new();
            if let Some(obj) = value.as_object() {
                for (key, val) in obj {
                    if key != "tool" {
                        map.insert(key.clone(), val.clone());
                    }
                }
            }
            serde_json::Value::Object(map)
        };
        let event = serde_json::json!({
            "tool_name": name,
            "tool_input": input,
        });
        return Ok((name.clone(), name, event));
    }
    bail!("simulation JSON must specify `tool`, `tool_name`, or `toolCall.name`");
}

fn current_git_branch(project_root: &Path) -> Option<String> {
    Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["symbolic-ref", "--quiet", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|branch| !branch.is_empty())
}

fn run_simulation(
    project_root: &Path,
    config: &Config,
    spec: &str,
    expect: Option<ExpectedDecision>,
    json: bool,
) -> Result<()> {
    let raw_payload = load_simulation_payload(project_root, spec)?;
    let (raw_tool, canonical_tool, event) = normalize_simulation_event(raw_payload)?;
    let branch = current_git_branch(project_root);
    let eval = evaluate_pre_tool(
        &event,
        Some(config),
        Some(project_root),
        Some(project_root),
        &config.default_branch,
        branch.as_deref(),
    );

    let mut targets = Vec::new();
    for target in &config.targets {
        let intercepted = target_intercepts_pre_tool(config, *target, &raw_tool, &canonical_tool);
        if intercepted {
            targets.push(SimulationTargetRow {
                target: target.to_string(),
                intercepted: true,
                decision: if eval.allowed { "allow" } else { "deny" },
                rule: eval.rule.clone(),
                reason: eval.reason.clone(),
            });
        } else {
            targets.push(SimulationTargetRow {
                target: target.to_string(),
                intercepted: false,
                decision: "not-intercepted",
                rule: None,
                reason: Some(format!(
                    "{} pre-tool hook matchers do not intercept `{}`",
                    target, canonical_tool
                )),
            });
        }
    }

    let expectation_met = match expect {
        None => true,
        Some(ExpectedDecision::Allow) => eval.allowed,
        Some(ExpectedDecision::Deny) => {
            !eval.allowed
                && targets
                    .iter()
                    .any(|row| row.intercepted && row.decision == "deny")
        }
    };

    let report = SimulationReport {
        tool: canonical_tool,
        overall_allowed: eval.allowed,
        rule: eval.rule,
        reason: eval.reason,
        expected: expect.map(|val| match val {
            ExpectedDecision::Allow => "allow",
            ExpectedDecision::Deny => "deny",
        }),
        expectation_met,
        targets,
    };

    if json {
        print_json(&report)?;
    } else {
        println!(
            "simulate `{}`: {}",
            report.tool,
            if report.overall_allowed {
                "ALLOW"
            } else {
                "DENY"
            }
        );
        if let Some(rule) = &report.rule {
            println!("  rule: {rule}");
        }
        if let Some(reason) = &report.reason {
            println!("  reason: {reason}");
        }
        println!();
        println!(
            "{:<12} {:<12} {:<16} DETAIL",
            "TARGET", "INTERCEPTED", "DECISION"
        );
        for row in &report.targets {
            let detail = row
                .rule
                .as_deref()
                .or(row.reason.as_deref())
                .unwrap_or("ok");
            println!(
                "{:<12} {:<12} {:<16} {}",
                row.target, row.intercepted, row.decision, detail
            );
        }
    }

    if !expectation_met {
        bail!(
            "simulation expectation `{}` failed for tool `{}`",
            report.expected.unwrap_or("unknown"),
            report.tool
        );
    }
    Ok(())
}

pub(super) fn source_label(source: &crate::canon::Source) -> String {
    match source.layer {
        Layer::Global => "global".to_owned(),
        Layer::Pack => format!("pack:{}", source.pack.as_deref().unwrap_or("unknown")),
        Layer::Project => "project".to_owned(),
    }
}

fn hook_profile(target: Target) -> (&'static str, &'static str, &'static str) {
    match target {
        Target::Claude => (
            "claude-project-hook",
            "claude-code",
            "compatible Base on PATH and project hooks enabled",
        ),
        Target::Codex => (
            "codex-project-hook",
            "codex-local",
            "compatible Base on PATH, hooks feature enabled, and exact .codex hook definition trusted",
        ),
        Target::Copilot => (
            "copilot-repo-hook",
            "copilot-cli-cloud",
            "compatible Base on PATH and repository hooks enabled; host timeouts are fail-open",
        ),
        Target::Cursor => (
            "cursor-project-hook",
            "cursor",
            "compatible Base on PATH and Cursor project hooks enabled; shell execution is hook-gated",
        ),
        Target::Gemini => (
            "gemini-project-hook",
            "gemini-cli",
            "compatible Base on PATH and Gemini CLI project hooks enabled",
        ),
        Target::Antigravity => (
            "antigravity-project-hook",
            "antigravity",
            "compatible Base on PATH and Antigravity workspace hooks enabled",
        ),
        Target::Dsh => (
            "dsh-runtime",
            "dsh",
            "no harness-native hook surface; policies render as prose fallback",
        ),
    }
}

fn agent_profile(target: Target) -> &'static str {
    match target {
        Target::Claude => "claude-subagent",
        Target::Codex => "codex-subagent",
        Target::Copilot => "copilot-custom-agent",
        Target::Cursor => "cursor-subagent",
        Target::Gemini => "gemini-subagent",
        Target::Antigravity => "advisory-instructions",
        Target::Dsh => "runtime-adapter",
    }
}

fn agent_scope(target: Target) -> &'static str {
    match target {
        Target::Claude => "claude-code",
        Target::Codex => "codex",
        Target::Copilot => "copilot-ide-cli-cloud",
        Target::Cursor => "cursor",
        Target::Gemini => "gemini-cli",
        Target::Antigravity => "antigravity",
        Target::Dsh => "dsh",
    }
}

fn skill_profile(target: Target) -> &'static str {
    match target {
        Target::Claude => "claude-skill",
        Target::Codex | Target::Copilot | Target::Gemini | Target::Antigravity | Target::Dsh => {
            "agent-skill"
        }
        Target::Cursor => "cursor-skill",
    }
}

fn skill_scope(target: Target) -> &'static str {
    match target {
        Target::Claude => "claude-code",
        Target::Codex => "codex",
        Target::Copilot => "copilot-cli-cloud",
        Target::Cursor => "cursor",
        Target::Gemini => "gemini-cli",
        Target::Antigravity => "antigravity",
        Target::Dsh => "dsh",
    }
}

struct HookRuntime {
    ready: bool,
    reason: String,
}

fn hook_runtime_on_path(requirement: Option<&str>) -> HookRuntime {
    let Some(path) = env::var_os("PATH") else {
        return HookRuntime {
            ready: false,
            reason: "PATH is unset".to_owned(),
        };
    };
    let name = if cfg!(windows) { "base.exe" } else { "base" };
    let Some(binary) = env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|path| is_executable(path))
    else {
        return HookRuntime {
            ready: false,
            reason: "no base executable resolved".to_owned(),
        };
    };
    let mut command = Command::new(&binary);
    command.args([
        "__hook",
        "capabilities",
        "--require-feature",
        "pre-tool",
        "--require-feature",
        "policy",
    ]);
    if let Some(requirement) = requirement {
        command.args(["--require", requirement]);
    }
    let output = command.output();
    match output {
        Ok(output) if output.status.success() => {
            let value = serde_json::from_slice::<serde_json::Value>(&output.stdout).ok();
            let protocol = value
                .as_ref()
                .and_then(|v| v.get("protocol"))
                .and_then(serde_json::Value::as_u64);
            let compatible = value.as_ref().is_some_and(|value| {
                let features = value.get("features").and_then(serde_json::Value::as_array);
                matches!(protocol, Some(1 | 2))
                    && value
                        .get("version")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|version| semver::Version::parse(version).ok())
                        .is_some()
                    && ["pre-tool", "policy"].iter().all(|required| {
                        features.is_some_and(|features| {
                            features
                                .iter()
                                .any(|feature| feature.as_str() == Some(required))
                        })
                    })
            });
            if compatible {
                HookRuntime {
                    ready: true,
                    reason: format!(
                        "{} supports hook protocol {}",
                        binary.display(),
                        protocol.unwrap_or(2)
                    ),
                }
            } else {
                HookRuntime {
                    ready: false,
                    reason: format!(
                        "{} returned an incompatible capability record",
                        binary.display()
                    ),
                }
            }
        }
        Ok(_) => HookRuntime {
            ready: false,
            reason: format!("{} predates hook protocol 1", binary.display()),
        },
        Err(error) => HookRuntime {
            ready: false,
            reason: format!("{} could not be probed: {error}", binary.display()),
        },
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn print_notes(config: &crate::config::Config) {
    let artifact_gates = config.gates.iter().any(|gate| {
        gate.kind == crate::config::GateKind::StageApproval && gate.satisfied_by.is_some()
    });
    println!();
    if config.targets.contains(&Target::Claude) {
        let stage_note = if artifact_gates {
            "stage approval is enforced through approval artifacts"
        } else {
            "stage approval is prompt-assisted"
        };
        println!(
            "claude: native agents, skills, and lifecycle hooks; standing denial uses permission rules plus PreToolUse; {stage_note}"
        );
    }
    if config.targets.contains(&Target::Codex) {
        println!(
            "codex: native agents, Agent Skills, and repository hooks; project hooks require compatible Base plus explicit trust through `/hooks`; project rules remain defense in depth"
        );
    }
    if config.targets.contains(&Target::Copilot) {
        println!(
            "copilot: custom agents, Agent Skills for CLI/cloud, VS Code prompt files, and CLI/cloud repository hooks; hooks require Base in the execution environment and host timeouts remain fail-open"
        );
    }
    if config.targets.contains(&Target::Cursor) {
        println!(
            "cursor: always-applied .cursor/rules/base.mdc, subagents, skills, and project hooks (sessionStart, beforeShellExecution, afterShellExecution, sessionEnd); non-shell tool gates retain prose fallback"
        );
    }
    if config.targets.contains(&Target::Gemini) {
        println!(
            "gemini: shared AGENTS.md (via .gemini/settings.json context.fileName), subagents (.gemini/agents/), Agent Skills (.agents/skills/), and project hooks (SessionStart, BeforeTool, AfterTool, SessionEnd)"
        );
    }
    if config.targets.contains(&Target::Antigravity) {
        println!(
            "antigravity: shared AGENTS.md (advisory agents), Agent Skills (.agents/skills/), and workspace hooks (.agents/hooks.json: SessionStart, PreToolUse, PostToolUse)"
        );
    }
}
