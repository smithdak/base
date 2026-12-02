//! Inverse reader: understand another agent system well enough to design a better
//! one. This is the reverse of `render.rs` (canon → harness) and the "understand"
//! half of pack migration.
//!
//! The reader NEVER writes canon and NEVER designs the target. Migration produces a
//! capability-first, consolidated, base-native system authored by the `/migrate`
//! agent under a written architecture doctrine (docs/DECISIONS.md D-028/D-029) — it
//! is a redesign, not a 1:1 mirror. So this module's whole job is to expose the
//! source's structure clearly: the definition inventory, capability clusters and
//! redundancy signals that make over-fragmentation visible, the raw material
//! (knowledge / state / tooling / generated) classified by content type, and a
//! summary of harness config. It reports signals; the agent makes the decisions.
//!
//! Claude Code source formats verified against code.claude.com/docs on 2026-07-21.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::canon::split_frontmatter;

/// The date the harness source formats this reader targets were verified.
/// Mirror `docs/ADAPTERS.md` discipline: re-verify before changing the mapping.
pub const FORMAT_VERIFIED: &str = "2026-11-28";

/// The four lifecycle events a canon policy can bind (`PolicyEvent`). Every other
/// Claude hook event is reported but not migratable to a canon policy.
const MAPPABLE_HOOK_EVENTS: &[(&str, &str)] = &[
    ("SessionStart", "session-start"),
    ("PreToolUse", "pre-tool-use"),
    ("PostToolUse", "post-tool-use"),
    ("SessionEnd", "session-end"),
];

const PORTABLE_AGENT_FIELDS: &[&str] =
    &["name", "description", "tools", "skills", "permissionMode"];
const PORTABLE_SKILL_FIELDS: &[&str] = &["name", "description", "when_to_use", "argument-hint"];

/// Standard definition directories, never treated as bespoke content.
const DEFINITION_DIRS: &[&str] = &["agents", "skills", "commands"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    Plugin,
    LooseClaude,
    LooseCursor,
    LooseCopilot,
    LooseCodex,
    LooseGemini,
    LooseAntigravity,
    MultiHarness,
}

/// The canon kind a source definition would become. The reader proposes; the
/// migration agent decides whether the definition survives the redesign at all.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CanonKind {
    PackManifest,
    Agent,
    Skill,
    Pipeline,
    Policy,
    Rule,
    Gate,
}

/// How faithfully a source definition maps onto a canon kind, before any redesign.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Fidelity {
    Native,
    Partial,
    Manual,
    OutOfCanon,
}

/// The content type of the bespoke material a source directory holds — what raw
/// material exists for the redesign to carry, rebuild, or drop.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    /// Durable domain facts — carry as authored knowledge.
    Knowledge,
    /// Runtime state, logs, mirrors — rebuild in base's work/runs/state, don't copy.
    State,
    /// Scripts and integrations — out of canon (D-015); reproduce only if a capability.
    Tooling,
    /// Generated reports, dashboards, scan output — out of scope; regenerate.
    Generated,
    /// Could not be classified — surfaced for human judgment.
    Unclassified,
}

#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    pub source: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<CanonKind>,
    pub fidelity: Fidelity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Tools an agent declares — used for redundancy clustering.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub claude_only_fields: Vec<String>,
}

impl Artifact {
    fn definition(source: String, name: String, target: CanonKind, fidelity: Fidelity) -> Self {
        Self {
            source,
            name,
            target: Some(target),
            fidelity,
            description: None,
            tools: Vec::new(),
            notes: Vec::new(),
            claude_only_fields: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginInfo {
    pub name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<String>,
}

/// A group of near-duplicate definitions — the signal that makes over-fragmentation
/// visible so the redesign can consolidate. A signal, never a decision.
#[derive(Debug, Clone, Serialize)]
pub struct Cluster {
    pub kind: String,
    pub label: String,
    pub members: Vec<String>,
    pub note: String,
}

/// Permissions and MCP servers, summarized rather than enumerated. Harness config
/// is not canon (D-015); a 300-entry allowlist is one summary, not 300 artifacts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ConfigSummary {
    pub allow: usize,
    pub deny: usize,
    pub ask: usize,
    pub allow_by_prefix: BTreeMap<String, usize>,
    /// Deny rules that read like standing-denial gates worth reproducing.
    pub gate_candidates: Vec<String>,
    /// All parsed `permissions.deny` rules preserved for `[security]` migration suggestions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deny_rules: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub sources: Vec<String>,
}

impl ConfigSummary {
    pub fn is_empty(&self) -> bool {
        self.allow == 0
            && self.deny == 0
            && self.ask == 0
            && self.mcp_servers.is_empty()
            && self.sources.is_empty()
    }
}

/// A recursive rollup of one bespoke directory's content.
#[derive(Debug, Clone, Serialize)]
pub struct DirRollup {
    pub path: String,
    pub category: Category,
    pub files: usize,
    pub bytes: u64,
    pub samples: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Summary {
    pub agents: usize,
    pub skills: usize,
    pub commands: usize,
    pub policies: usize,
    pub other_hooks: usize,
    pub knowledge_dirs: usize,
    pub state_dirs: usize,
    pub tooling_dirs: usize,
    pub generated_dirs: usize,
    pub files_scanned: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Scorecard {
    pub overall: u8,
    pub grade: String,
    pub sprawl: u8,
    pub portability: u8,
    pub governance: u8,
    #[serde(default)]
    pub findings: Vec<ScoreFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreFinding {
    pub dimension: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ScaffoldOptions {
    pub out_canon_dir: PathBuf,
    pub default_branch: String,
    pub existing_pipeline_ids: BTreeSet<String>,
    pub existing_agent_ids: BTreeSet<String>,
    pub existing_skill_ids: BTreeSet<String>,
    pub existing_rule_ids: BTreeSet<String>,
}

impl Default for ScaffoldOptions {
    fn default() -> Self {
        Self {
            out_canon_dir: PathBuf::new(),
            default_branch: "main".to_owned(),
            existing_pipeline_ids: BTreeSet::new(),
            existing_agent_ids: BTreeSet::new(),
            existing_skill_ids: BTreeSet::new(),
            existing_rule_ids: BTreeSet::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ScaffoldedItem {
    pub kind: String,
    pub id: String,
    pub source: String,
    pub destination: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SkippedScaffoldItem {
    pub kind: String,
    pub name: String,
    pub source: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ScaffoldSecuritySuggestions {
    pub protected_paths: Vec<String>,
    pub deny_read_paths: Vec<String>,
    pub deny_commands: Vec<Vec<String>>,
    pub unmapped_rules: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ScaffoldReport {
    pub output_dir: String,
    pub created: Vec<ScaffoldedItem>,
    pub skipped: Vec<SkippedScaffoldItem>,
    pub deduplicated: Vec<String>,
    pub security_suggestions: ScaffoldSecuritySuggestions,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lifted_sources: Vec<String>,
}

/// The full understanding of a source system.
#[derive(Debug, Clone, Serialize)]
pub struct Ingestion {
    pub source_kind: SourceKind,
    pub harnesses: Vec<String>,
    pub root: String,
    pub claude_dir: String,
    pub format_verified: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginInfo>,
    /// Agents, skills, commands, hooks, gate candidates — the migratable core.
    pub definitions: Vec<Artifact>,
    /// Redundancy / fragmentation signals over the definitions.
    pub clusters: Vec<Cluster>,
    pub config: ConfigSummary,
    /// Bespoke directories classified by content type.
    pub content: Vec<DirRollup>,
    /// What base adds on top of a faithful reproduction.
    pub improvements: Vec<String>,
    pub summary: Summary,
    pub scorecard: Scorecard,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scaffold: Option<ScaffoldReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetRepoSummary {
    pub name: String,
    pub relative_path: String,
    pub source_kind: SourceKind,
    pub harnesses: Vec<String>,
    pub base_managed: bool,
    pub summary: Summary,
    pub scorecard: Scorecard,
    pub cluster_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_finding: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetRepoError {
    pub relative_path: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FleetRepoDelta {
    pub relative_path: String,
    pub baseline_overall: u8,
    pub current_overall: u8,
    pub delta: i16,
    pub baseline_grade: String,
    pub current_grade: String,
    pub baseline_managed: bool,
    pub current_managed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FleetDiff {
    pub baseline_path: String,
    pub overall_delta: i16,
    pub sprawl_delta: i16,
    pub portability_delta: i16,
    pub governance_delta: i16,
    pub coverage_delta: i16,
    pub governed_delta: i64,
    pub improved: Vec<FleetRepoDelta>,
    pub regressed: Vec<FleetRepoDelta>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scan_errors: Vec<String>,
    pub unchanged_count: usize,
    pub has_regression: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetIngestion {
    pub root: String,
    pub format_verified: String,
    pub repo_count: usize,
    pub governed_count: usize,
    pub ungoverned_count: usize,
    pub coverage_pct: u8,
    pub average_overall: u8,
    pub average_sprawl: u8,
    pub average_portability: u8,
    pub average_governance: u8,
    pub grade: String,
    pub min_overall: u8,
    pub max_overall: u8,
    #[serde(default)]
    pub grade_distribution: BTreeMap<String, usize>,
    #[serde(default)]
    pub harness_adoption: BTreeMap<String, usize>,
    pub total_agents: usize,
    pub total_skills: usize,
    pub total_commands: usize,
    pub total_policies: usize,
    pub total_clusters: usize,
    #[serde(default)]
    pub top_risks: Vec<String>,
    pub repos: Vec<FleetRepoSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<FleetRepoError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<FleetDiff>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remediation: Vec<FleetRemediationItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetRemediationItem {
    pub relative_path: String,
    pub priority: String,
    pub overall: u8,
    pub reason: String,
    pub commands: Vec<String>,
}

pub fn build_fleet_remediation(fleet: &FleetIngestion) -> Vec<FleetRemediationItem> {
    let mut items = Vec::new();
    let root_path = Path::new(&fleet.root);
    for repo in &fleet.repos {
        let repo_path = if repo.relative_path == "." {
            root_path.to_path_buf()
        } else {
            root_path.join(&repo.relative_path)
        };
        let mut commands = Vec::new();
        let mut reasons = Vec::new();
        if !repo.base_managed {
            reasons.push("repository is ungoverned (no verified Base operating model)".to_owned());
            if repo.summary.agents
                + repo.summary.skills
                + repo.summary.commands
                + repo.summary.policies
                > 0
            {
                commands.push("base start --migrate".to_owned());
            } else {
                commands.push("base start".to_owned());
            }
            commands.push("base check && base sync --check".to_owned());
        } else {
            if let Ok(cfg) = crate::config::Config::load_for_audit(&repo_path)
                && cfg.version < crate::config::CONFIG_SCHEMA_V3
            {
                reasons.push(format!(
                    "legacy schema v{} (upgrade to v3 lockfile)",
                    cfg.version
                ));
                commands.push("base upgrade".to_owned());
            }
            if repo.scorecard.overall < 90 {
                reasons.push(format!(
                    "governance scorecard {}/100 ({})",
                    repo.scorecard.overall,
                    repo.top_finding.as_deref().unwrap_or("needs hardening")
                ));
                commands.push("base doctor --fix".to_owned());
                commands.push("base adopt --check-updates".to_owned());
                commands.push("base sync && base check".to_owned());
            }
        }
        if !commands.is_empty() {
            let priority = if !repo.base_managed || repo.scorecard.overall < 60 {
                "high"
            } else if repo.scorecard.overall < 80 {
                "medium"
            } else {
                "low"
            };
            items.push(FleetRemediationItem {
                relative_path: repo.relative_path.clone(),
                priority: priority.to_owned(),
                overall: repo.scorecard.overall,
                reason: reasons.join("; "),
                commands,
            });
        }
    }
    items.sort_by(|a, b| {
        finding_rank(&a.priority)
            .cmp(&finding_rank(&b.priority))
            .then_with(|| a.overall.cmp(&b.overall))
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });
    items
}

pub(crate) fn grade_for_score(score: u8) -> &'static str {
    match score {
        90..=100 => "A",
        80..=89 => "B",
        70..=79 => "C",
        60..=69 => "D",
        _ => "F",
    }
}

fn finding_rank(severity: &str) -> u8 {
    match severity {
        "high" => 0,
        "medium" => 1,
        "low" => 2,
        _ => 3,
    }
}

fn display_clean(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = resolved.to_string_lossy().replace('\\', "/");
    text.strip_prefix("//?/")
        .or_else(|| text.strip_prefix("\\\\?\\"))
        .unwrap_or(&text)
        .trim_end_matches('/')
        .to_owned()
}

/// Discover repositories or standalone harness directories under `root` and aggregate
/// an org-wide governance scorecard without modifying any repository files.
pub fn ingest_fleet(root: &Path) -> Result<FleetIngestion> {
    if !root.is_dir() {
        anyhow::bail!("fleet source {} is not a directory", root.display());
    }
    let clean_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut errors = Vec::new();
    let repo_dirs = discover_fleet_repos(&clean_root, &mut errors)?;
    if repo_dirs.is_empty() && errors.is_empty() {
        anyhow::bail!(
            "no repositories or harness directories discovered under {}",
            display_clean(&clean_root)
        );
    }

    let mut repos = Vec::with_capacity(repo_dirs.len());
    let mut grade_distribution: BTreeMap<String, usize> = ["A", "B", "C", "D", "F"]
        .into_iter()
        .map(|g| (g.to_owned(), 0usize))
        .collect();
    let mut harness_adoption: BTreeMap<String, usize> = BTreeMap::new();

    let mut sum_overall: usize = 0;
    let mut sum_sprawl: usize = 0;
    let mut sum_portability: usize = 0;
    let mut sum_governance: usize = 0;
    let mut min_overall = u8::MAX;
    let mut max_overall = 0u8;
    let mut governed_count = 0usize;
    let mut total_agents = 0usize;
    let mut total_skills = 0usize;
    let mut total_commands = 0usize;
    let mut total_policies = 0usize;
    let mut total_clusters = 0usize;
    let mut missing_hooks_count = 0usize;
    let mut sprawl_repos_count = 0usize;
    let mut below_threshold_count = 0usize;

    for repo_dir in repo_dirs {
        let relative_path = match repo_dir.strip_prefix(&clean_root) {
            Ok(rel) if rel.as_os_str().is_empty() => ".".to_owned(),
            Ok(rel) => display(rel),
            Err(_) => display_clean(&repo_dir),
        };
        let ingestion = match ingest(&repo_dir) {
            Ok(ing) => ing,
            Err(err) => {
                errors.push(FleetRepoError {
                    relative_path,
                    error: err.to_string(),
                });
                continue;
            }
        };
        let base_managed = ingestion.harnesses.iter().any(|h| h == "base");
        if base_managed {
            governed_count += 1;
        }
        for h in &ingestion.harnesses {
            *harness_adoption.entry(h.clone()).or_insert(0) += 1;
        }
        *grade_distribution
            .entry(ingestion.scorecard.grade.clone())
            .or_insert(0) += 1;

        sum_overall += usize::from(ingestion.scorecard.overall);
        sum_sprawl += usize::from(ingestion.scorecard.sprawl);
        sum_portability += usize::from(ingestion.scorecard.portability);
        sum_governance += usize::from(ingestion.scorecard.governance);
        min_overall = min_overall.min(ingestion.scorecard.overall);
        max_overall = max_overall.max(ingestion.scorecard.overall);

        total_agents += ingestion.summary.agents;
        total_skills += ingestion.summary.skills;
        total_commands += ingestion.summary.commands;
        total_policies += ingestion.summary.policies;
        total_clusters += ingestion.clusters.len();

        if ingestion.summary.policies == 0 {
            missing_hooks_count += 1;
        }
        if !ingestion.clusters.is_empty() {
            sprawl_repos_count += 1;
        }
        if ingestion.scorecard.overall < 70 {
            below_threshold_count += 1;
        }

        let top_finding = ingestion
            .scorecard
            .findings
            .iter()
            .filter(|f| f.severity != "ok")
            .min_by_key(|f| finding_rank(&f.severity))
            .map(|f| f.message.clone());

        let name = repo_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| relative_path.clone());

        repos.push(FleetRepoSummary {
            name,
            relative_path,
            source_kind: ingestion.source_kind,
            harnesses: ingestion.harnesses,
            base_managed,
            cluster_count: ingestion.clusters.len(),
            summary: ingestion.summary,
            scorecard: ingestion.scorecard,
            top_finding,
        });
    }

    if repos.is_empty() {
        anyhow::bail!(
            "failed to audit any repositories under {}: {}",
            display_clean(&clean_root),
            errors
                .iter()
                .map(|e| format!("{}: {}", e.relative_path, e.error))
                .collect::<Vec<_>>()
                .join("; ")
        );
    }

    repos.sort_by(|a, b| {
        a.scorecard
            .overall
            .cmp(&b.scorecard.overall)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });

    let repo_count = repos.len();
    let avg = |sum: usize| -> u8 { ((sum + repo_count / 2) / repo_count).min(100) as u8 };
    let average_overall = avg(sum_overall);
    let average_sprawl = avg(sum_sprawl);
    let average_portability = avg(sum_portability);
    let average_governance = avg(sum_governance);
    let ungoverned_count = repo_count - governed_count;
    let coverage_pct = ((governed_count * 100 + repo_count / 2) / repo_count).min(100) as u8;
    let grade = grade_for_score(average_overall).to_owned();

    let mut top_risks = Vec::new();
    if ungoverned_count > 0 {
        top_risks.push(format!(
            "{ungoverned_count} of {repo_count} repositories lack a verified Base canonical operating model (.base/base.toml)"
        ));
    }
    if missing_hooks_count > 0 {
        top_risks.push(format!(
            "{missing_hooks_count} of {repo_count} repositories have zero lifecycle policy hooks enforcing runtime guardrails"
        ));
    }
    if sprawl_repos_count > 0 {
        top_risks.push(format!(
            "{sprawl_repos_count} repositories exhibit cross-agent sprawl or duplicated tool clusters ({total_clusters} signal(s) total)"
        ));
    }
    if below_threshold_count > 0 {
        top_risks.push(format!(
            "{below_threshold_count} repositories score below 70/100 (Grade D/F) and fail standard CI governance gates"
        ));
    }
    if !errors.is_empty() {
        top_risks.push(format!(
            "{} path(s) could not be fully scanned due to I/O or permission errors",
            errors.len()
        ));
    }
    if top_risks.is_empty() {
        top_risks.push(format!(
            "All {repo_count} audited repositories maintain Base-governed lifecycle controls and Grade A–C hygiene"
        ));
    }

    Ok(FleetIngestion {
        root: display_clean(&clean_root),
        format_verified: FORMAT_VERIFIED.to_owned(),
        repo_count,
        governed_count,
        ungoverned_count,
        coverage_pct,
        average_overall,
        average_sprawl,
        average_portability,
        average_governance,
        grade,
        min_overall,
        max_overall,
        grade_distribution,
        harness_adoption,
        total_agents,
        total_skills,
        total_commands,
        total_policies,
        total_clusters,
        top_risks,
        repos,
        errors,
        diff: None,
        remediation: Vec::new(),
    })
}

fn discover_fleet_repos(root: &Path, errors: &mut Vec<FleetRepoError>) -> Result<Vec<PathBuf>> {
    if is_fleet_candidate(root) {
        return Ok(vec![root.to_path_buf()]);
    }
    let mut found = Vec::new();
    collect_fleet_repos(root, root, 0, &mut found, errors);
    found.sort();
    found.dedup();
    Ok(found)
}

fn collect_fleet_repos(
    scan_root: &Path,
    dir: &Path,
    depth: usize,
    found: &mut Vec<PathBuf>,
    errors: &mut Vec<FleetRepoError>,
) {
    const MAX_DEPTH: usize = 3;
    if depth >= MAX_DEPTH {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            let rel = dir
                .strip_prefix(scan_root)
                .map(display)
                .unwrap_or_else(|_| display(dir));
            errors.push(FleetRepoError {
                relative_path: if rel.is_empty() { ".".to_owned() } else { rel },
                error: err.to_string(),
            });
            return;
        }
    };
    let mut children = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path)
            && crate::integrity::is_link_or_reparse_point(&meta)
        {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.')
            || matches!(
                name.as_ref(),
                "node_modules" | "target" | "dist" | "build" | "venv" | "vendor" | "__pycache__"
            )
        {
            continue;
        }
        children.push(path);
    }
    children.sort();
    for child in children {
        if is_fleet_candidate(&child) {
            found.push(child);
        } else {
            collect_fleet_repos(scan_root, &child, depth + 1, found, errors);
        }
    }
}

fn is_fleet_candidate(dir: &Path) -> bool {
    const MARKERS: &[&str] = &[
        ".git",
        ".base/base.toml",
        ".claude-plugin/plugin.json",
        ".claude",
        ".cursor",
        ".cursorrules",
        ".codex",
        ".gemini",
        ".github/agents",
        ".github/prompts",
        ".github/hooks",
        ".github/copilot-instructions.md",
        ".agents/skills",
        ".agents/hooks.json",
        ".agents/rules",
        ".agents/plugins",
        "CLAUDE.md",
        "AGENTS.md",
        "GEMINI.md",
    ];
    MARKERS
        .iter()
        .any(|marker| fs::symlink_metadata(dir.join(marker)).is_ok())
}

/// Resolve the project root and the `.claude` directory from whatever the user
/// pointed at — the project root, or the `.claude` directory itself.
fn resolve_roots(path: &Path) -> (PathBuf, PathBuf, bool) {
    // A plugin root carries its manifest; definitions sit at the root itself.
    if is_regular_dir_no_link(&path.join(".claude-plugin"))
        && is_regular_file_no_link(&path.join(".claude-plugin").join("plugin.json"))
    {
        let nested = path.join(".claude");
        let claude_dir = if is_regular_dir_no_link(&nested) {
            nested
        } else {
            path.to_path_buf()
        };
        return (path.to_path_buf(), claude_dir, false);
    }
    let nested = path.join(".claude");
    if is_regular_dir_no_link(&nested) {
        return (path.to_path_buf(), nested, false);
    }
    // Only treat `path` as a direct `.claude` folder when explicitly named `.claude`
    // or when it is a loose bundle carrying Claude config markers without repository/project markers.
    let has_repo_or_project_root = [
        ".git",
        ".base",
        ".cursor",
        ".codex",
        ".gemini",
        ".github",
        ".agents",
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
    ]
    .iter()
    .any(|m| fs::symlink_metadata(path.join(m)).is_ok());
    let has_claude_marker = ["settings.json", "settings.local.json", "CLAUDE.md"]
        .iter()
        .any(|m| is_regular_file_no_link(&path.join(m)));
    let is_claude_dir = is_regular_dir_no_link(path)
        && (path.file_name().and_then(|name| name.to_str()) == Some(".claude")
            || (!has_repo_or_project_root
                && has_claude_marker
                && DEFINITION_DIRS
                    .iter()
                    .any(|kind| is_regular_dir_no_link(&path.join(kind)))));
    if is_claude_dir {
        let (project_root, resolved_claude) = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                (parent.to_path_buf(), path.to_path_buf())
            }
            _ => match std::path::absolute(path)
                .ok()
                .or_else(|| path.canonicalize().ok())
            {
                Some(abs) => match abs.parent() {
                    Some(parent) => (parent.to_path_buf(), abs),
                    None => (abs.clone(), abs),
                },
                None => (path.to_path_buf(), path.to_path_buf()),
            },
        };
        return (project_root, resolved_claude, true);
    }
    (path.to_path_buf(), path.to_path_buf(), false)
}

/// Understand the source system rooted at `path`.
pub fn ingest(path: &Path) -> Result<Ingestion> {
    let path_meta = fs::symlink_metadata(path)
        .with_context(|| format!("ingest source {} is not a directory", path.display()))?;
    if crate::integrity::is_link_or_reparse_point(&path_meta) {
        anyhow::bail!(
            "ingest source {} traverses a symlink or reparse point",
            path.display()
        );
    }
    if !path_meta.is_dir() {
        anyhow::bail!("ingest source {} is not a directory", path.display());
    }
    let (project_root, claude_dir, direct_claude) = resolve_roots(path);

    let manifest_path = project_root.join(".claude-plugin").join("plugin.json");
    let has_plugin = is_regular_dir_no_link(&project_root.join(".claude-plugin"))
        && is_regular_file_no_link(&manifest_path);
    let plugin = if has_plugin {
        Some(read_plugin(&manifest_path)?)
    } else {
        None
    };

    // Definitions live under either the project root (plugin layout) or the
    // `.claude` directory (loose layout); search both, de-duplicated.
    let mut bases: Vec<PathBuf> = vec![claude_dir.clone()];
    if project_root != claude_dir {
        bases.push(project_root.clone());
    }

    let mut definitions = Vec::new();
    if let Some(info) = &plugin {
        let mut manifest = Artifact::definition(
            ".claude-plugin/plugin.json".to_owned(),
            info.name.clone().unwrap_or_else(|| "plugin".to_owned()),
            CanonKind::PackManifest,
            Fidelity::Native,
        );
        manifest.description = info.description.clone();
        manifest.notes.push(
            "plugin manifest ≈ pack.md; carry author/homepage/keywords into the manifest body"
                .to_owned(),
        );
        definitions.push(manifest);
    }

    let claude_before = definitions.len();
    read_agents(&bases, &project_root, &mut definitions)?;
    read_skills(&bases, &project_root, &mut definitions)?;
    read_commands(&bases, &project_root, &mut definitions)?;

    let mut config = ConfigSummary::default();
    read_settings(&project_root, &claude_dir, &mut definitions, &mut config)?;
    read_mcp(&project_root, &claude_dir, &plugin, &mut config);
    read_instructions(&project_root, &claude_dir, &mut definitions);

    let mut harnesses = Vec::new();
    if has_plugin
        || direct_claude
        || is_regular_dir_no_link(&project_root.join(".claude"))
        || is_regular_file_no_link(&project_root.join("CLAUDE.md"))
        || definitions.len() > claude_before
        || !config.is_empty()
    {
        push_unique(&mut harnesses, "claude".to_owned());
    }

    let base_health = if !direct_claude {
        inspect_base_health(&project_root)
    } else {
        BaseHealth::default()
    };

    if !direct_claude {
        if read_cursor_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "cursor".to_owned());
        }
        let codex_scan = read_codex_surfaces(&project_root, &mut definitions)?;
        if codex_scan.codex_dir_found {
            push_unique(&mut harnesses, "codex".to_owned());
        }
        if read_copilot_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "copilot".to_owned());
        }
        if read_gemini_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "gemini".to_owned());
        }
        if read_antigravity_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "antigravity".to_owned());
        }
        if read_shared_agent_skills(&project_root, &mut definitions)?
            && !harnesses
                .iter()
                .any(|h| matches!(h.as_str(), "codex" | "copilot" | "gemini" | "antigravity"))
        {
            push_unique(&mut harnesses, "codex".to_owned());
        }
        if codex_scan.agents_md_found
            && !harnesses
                .iter()
                .any(|h| matches!(h.as_str(), "codex" | "gemini" | "antigravity"))
        {
            push_unique(&mut harnesses, "codex".to_owned());
        }
        if base_health.valid {
            push_unique(&mut harnesses, "base".to_owned());
        }
    }
    harnesses.sort();

    let non_base: Vec<&str> = harnesses
        .iter()
        .map(String::as_str)
        .filter(|h| *h != "base")
        .collect();
    let source_kind = if has_plugin {
        SourceKind::Plugin
    } else if non_base.len() > 1 {
        SourceKind::MultiHarness
    } else {
        match non_base.first().copied() {
            Some("cursor") => SourceKind::LooseCursor,
            Some("copilot") => SourceKind::LooseCopilot,
            Some("codex") => SourceKind::LooseCodex,
            Some("gemini") => SourceKind::LooseGemini,
            Some("antigravity") => SourceKind::LooseAntigravity,
            _ => SourceKind::LooseClaude,
        }
    };

    let clusters = cluster_definitions(&definitions, &base_health.generated_paths);
    let definitions = deduplicate_base_generated(definitions, &base_health.generated_paths);
    let scan_claude_content =
        has_plugin || direct_claude || is_regular_dir_no_link(&project_root.join(".claude"));
    let (content, files_scanned) = if scan_claude_content {
        classify_content(&claude_dir, &project_root)
    } else {
        (Vec::new(), 0)
    };

    let ingestion = Ingestion {
        source_kind,
        harnesses,
        root: display_clean(&project_root),
        claude_dir: display_clean(&claude_dir),
        format_verified: FORMAT_VERIFIED.to_owned(),
        plugin,
        definitions,
        clusters,
        config,
        content,
        improvements: improvements(),
        summary: Summary::default(),
        scorecard: Scorecard::default(),
        scaffold: None,
    };
    Ok(finish(ingestion, files_scanned, &base_health))
}

fn finish(mut ingestion: Ingestion, files_scanned: usize, base_health: &BaseHealth) -> Ingestion {
    let mut source_files = BTreeSet::new();
    for def in &ingestion.definitions {
        let base_path = def.source.split('#').next().unwrap_or(&def.source);
        if !base_path.is_empty() {
            source_files.insert(base_path);
        }
    }
    for src in &ingestion.config.sources {
        source_files.insert(src.as_str());
    }
    let mut summary = Summary {
        files_scanned: files_scanned + source_files.len(),
        ..Summary::default()
    };
    for def in &ingestion.definitions {
        match def.target {
            Some(CanonKind::Agent) => summary.agents += 1,
            Some(CanonKind::Skill) => summary.skills += 1,
            Some(CanonKind::Pipeline) => summary.commands += 1,
            Some(CanonKind::Policy) => summary.policies += 1,
            _ if def.name.contains("[") => summary.other_hooks += 1,
            _ => {}
        }
    }
    for dir in &ingestion.content {
        match dir.category {
            Category::Knowledge => summary.knowledge_dirs += 1,
            Category::State => summary.state_dirs += 1,
            Category::Tooling => summary.tooling_dirs += 1,
            Category::Generated => summary.generated_dirs += 1,
            Category::Unclassified => {}
        }
    }
    ingestion
        .definitions
        .sort_by(|a, b| a.source.cmp(&b.source).then(a.name.cmp(&b.name)));
    ingestion.content.sort_by(|a, b| a.path.cmp(&b.path));
    ingestion.summary = summary;
    ingestion.scorecard = build_scorecard(&ingestion, base_health);
    ingestion
}

fn build_scorecard(ingestion: &Ingestion, base_health: &BaseHealth) -> Scorecard {
    let s = &ingestion.summary;
    let c = &ingestion.config;
    let has_valid_base = base_health.valid;
    let non_base_count = ingestion.harnesses.iter().filter(|h| *h != "base").count();
    let mut findings = Vec::new();

    // 1. Sprawl Control
    let mut sprawl: i32 = 100;
    let cluster_penalty = (ingestion.clusters.len() as i32 * 20).min(60);
    if cluster_penalty > 0 {
        sprawl -= cluster_penalty;
        findings.push(ScoreFinding {
            dimension: "sprawl".to_owned(),
            severity: "high".to_owned(),
            message: format!(
                "{} over-fragmentation signal(s) detected; consolidate duplicate agents into roles + pipelines",
                ingestion.clusters.len()
            ),
        });
    }
    if s.agents > 8 {
        sprawl -= (((s.agents - 8) * 3) as i32).min(30);
    }
    if c.allow > 25 {
        sprawl -= 15;
        findings.push(ScoreFinding {
            dimension: "sprawl".to_owned(),
            severity: "medium".to_owned(),
            message: format!(
                "{} local permission allowlist entries; replace ad-hoc allows with explicit repository policy",
                c.allow
            ),
        });
    }
    if s.state_dirs + s.generated_dirs > 0 {
        sprawl -= 10;
        let mut parts = Vec::new();
        if s.state_dirs > 0 {
            parts.push(format!("{} runtime state", s.state_dirs));
        }
        if s.generated_dirs > 0 {
            parts.push(format!("{} generated dir(s)", s.generated_dirs));
        }
        findings.push(ScoreFinding {
            dimension: "sprawl".to_owned(),
            severity: "medium".to_owned(),
            message: format!("{} mixed into harness config", parts.join(" and ")),
        });
    }

    // 2. Cross-Harness Portability
    let mut portability: i32 = 100;
    if !base_health.present {
        if non_base_count <= 1 {
            portability -= 35;
            findings.push(ScoreFinding {
                dimension: "portability".to_owned(),
                severity: "high".to_owned(),
                message: if non_base_count == 0 {
                    "no portable Base canon or harness operating model detected".to_owned()
                } else {
                    format!(
                        "workflow is locked into a single harness ({}) with no cross-harness canon",
                        ingestion.harnesses.join(", ")
                    )
                },
            });
        } else {
            portability -= 20;
            findings.push(ScoreFinding {
                dimension: "portability".to_owned(),
                severity: "medium".to_owned(),
                message: format!(
                    "{non_base_count} separate harness configs ({}) with no single canonical source — high drift risk",
                    ingestion.harnesses.join(", ")
                ),
            });
        }
    } else if !has_valid_base {
        portability -= 30;
    }
    let non_portable_defs = ingestion
        .definitions
        .iter()
        .filter(|d| !d.claude_only_fields.is_empty() || d.fidelity == Fidelity::Manual)
        .count();
    portability -= ((non_portable_defs * 4) as i32).min(30);
    if s.other_hooks > 0 {
        portability -= ((s.other_hooks * 5) as i32).min(20);
        findings.push(ScoreFinding {
            dimension: "portability".to_owned(),
            severity: "low".to_owned(),
            message: format!(
                "{} harness-specific hook(s) fall outside portable lifecycle events",
                s.other_hooks
            ),
        });
    }

    // 3. Governance & Proof
    let mut governance: i32 = 30;
    if s.policies > 0 {
        governance += 25;
    } else {
        findings.push(ScoreFinding {
            dimension: "governance".to_owned(),
            severity: "high".to_owned(),
            message: "no lifecycle policy hooks (pre-tool / session-start) found".to_owned(),
        });
    }
    let has_gates = !c.gate_candidates.is_empty()
        || ingestion
            .definitions
            .iter()
            .any(|d| d.target == Some(CanonKind::Gate))
        || (has_valid_base && base_health.has_gates);
    if has_gates {
        governance += 20;
    } else {
        findings.push(ScoreFinding {
            dimension: "governance".to_owned(),
            severity: "high".to_owned(),
            message: "no standing-denial or stage-approval gates protecting the default branch"
                .to_owned(),
        });
    }
    if has_valid_base {
        governance += 25;
        findings.push(ScoreFinding {
            dimension: "governance".to_owned(),
            severity: "ok".to_owned(),
            message: "managed by Base canonical operating model with drift-checked surfaces"
                .to_owned(),
        });
    } else if let Some(issue) = &base_health.issue {
        governance = governance.saturating_sub(45).min(45);
        findings.push(ScoreFinding {
            dimension: "governance".to_owned(),
            severity: "high".to_owned(),
            message: format!("Base operating model verification failed: {issue}"),
        });
    }
    if ingestion
        .definitions
        .iter()
        .any(|d| d.target == Some(CanonKind::Rule))
    {
        governance += 10;
    }
    if s.commands > 0 {
        governance += 10;
    }
    if s.policies == 0 {
        governance = governance.min(70);
    }
    if !has_gates {
        governance = governance.min(70);
    }
    if ingestion.definitions.is_empty() && !has_valid_base {
        governance = governance.min(20);
    }
    if c.allow > 50 && c.deny == 0 {
        governance -= 15;
    }

    let sprawl = sprawl.clamp(0, 100) as u8;
    let portability = portability.clamp(0, 100) as u8;
    let governance = governance.clamp(0, 100) as u8;
    let overall =
        ((u16::from(sprawl) * 30 + u16::from(portability) * 30 + u16::from(governance) * 40) / 100)
            as u8;
    let grade = grade_for_score(overall).to_owned();

    if findings.is_empty() {
        findings.push(ScoreFinding {
            dimension: "governance".to_owned(),
            severity: "ok".to_owned(),
            message: "no critical sprawl or governance gaps flagged".to_owned(),
        });
    }

    Scorecard {
        overall,
        grade,
        sprawl,
        portability,
        governance,
        findings,
    }
}

fn improvements() -> Vec<String> {
    [
        "capability-first design: consolidate over-fragmented agents into a few clear roles + pipelines",
        "work items + kanban with explicit human verdicts",
        "stage-approval gates recorded as artifacts, not utterances",
        "runs + append-only history ledger",
        "typed verifiers (pass | fail | inconclusive), never assumed success",
        "durable handoff + pickup for cross-session continuity",
        "cross-harness output — compile once to Claude Code, Codex, GitHub Copilot, Cursor, Gemini CLI, and Antigravity",
    ]
    .iter()
    .map(|item| (*item).to_owned())
    .collect()
}

// --- plugin manifest -------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PluginManifest {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    #[serde(rename = "mcpServers", default)]
    mcp_servers: Option<serde_json::Value>,
}

fn read_plugin(path: &Path) -> Result<PluginInfo> {
    let source = read_utf8_no_link(path)
        .with_context(|| format!("cannot read regular plugin manifest {}", path.display()))?;
    let manifest: PluginManifest = serde_json::from_str(&source)
        .with_context(|| format!("invalid plugin manifest JSON in {}", path.display()))?;
    let mcp_servers = manifest
        .mcp_servers
        .as_ref()
        .and_then(|value| value.as_object())
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default();
    Ok(PluginInfo {
        name: manifest.name,
        version: manifest.version,
        description: manifest.description,
        mcp_servers,
    })
}

// --- definitions: agents / skills / commands -------------------------------

#[derive(Debug, Deserialize)]
struct ClaudeFront {
    name: Option<String>,
    description: Option<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_yaml::Value>,
}

fn read_agents(bases: &[PathBuf], project_root: &Path, out: &mut Vec<Artifact>) -> Result<()> {
    for (relative, path) in markdown_files(bases, project_root, "agents") {
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let front = parse_front(&source);
        let tools = front
            .extra
            .get("tools")
            .map(yaml_string_list)
            .unwrap_or_default();
        let claude_only = non_portable_fields(&front.extra, PORTABLE_AGENT_FIELDS);
        let mut artifact = Artifact::definition(
            relative,
            front.name.unwrap_or_else(|| file_stem(&path)),
            CanonKind::Agent,
            if claude_only.is_empty() {
                Fidelity::Native
            } else {
                Fidelity::Partial
            },
        );
        artifact.description = front.description;
        artifact.tools = tools;
        if !claude_only.is_empty() {
            artifact.notes.push(format!(
                "Claude-only agent knobs not representable in canon: {}",
                claude_only.join(", ")
            ));
        }
        artifact.claude_only_fields = claude_only;
        out.push(artifact);
    }
    Ok(())
}

fn read_skills(bases: &[PathBuf], project_root: &Path, out: &mut Vec<Artifact>) -> Result<()> {
    for base in dedup(bases) {
        let skills_root = base.join("skills");
        if !is_safe_subdir(project_root, &skills_root) {
            continue;
        }
        for entry in fs::read_dir(&skills_root)
            .with_context(|| format!("cannot read {}", skills_root.display()))?
        {
            let entry = entry?;
            let entry_path = entry.path();
            if !is_regular_dir_no_link(&entry_path) {
                continue;
            }
            let skill_md = entry.path().join("SKILL.md");
            let Some(source) = read_safe_subfile(project_root, &skill_md) else {
                continue;
            };
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            let base_rel = rel(project_root, &base);
            let relative = if base_rel == "." {
                format!("skills/{dir_name}/SKILL.md")
            } else {
                format!("{base_rel}/skills/{dir_name}/SKILL.md")
            };
            let (front, body) = match split_frontmatter(&source) {
                Ok((fm, body)) => (parse_front_str(fm), body.to_owned()),
                Err(_) => (ClaudeFront::empty(), source.clone()),
            };
            let claude_only = non_portable_fields(&front.extra, PORTABLE_SKILL_FIELDS);
            let target = if looks_like_pipeline(&body) {
                CanonKind::Pipeline
            } else {
                CanonKind::Skill
            };
            let fidelity = match (target, claude_only.is_empty()) {
                (CanonKind::Pipeline, _) => Fidelity::Manual,
                (_, true) => Fidelity::Native,
                (_, false) => Fidelity::Partial,
            };
            let mut artifact =
                Artifact::definition(relative, front.name.unwrap_or(dir_name), target, fidelity);
            artifact.description = front.description;
            if target == CanonKind::Pipeline {
                artifact
                    .notes
                    .push("reads as a multi-step workflow — a pipeline candidate".to_owned());
            }
            if !claude_only.is_empty() {
                artifact.notes.push(format!(
                    "Claude-only skill knobs: {}",
                    claude_only.join(", ")
                ));
                artifact.claude_only_fields = claude_only;
            }
            out.push(artifact);
        }
    }
    Ok(())
}

fn read_commands(bases: &[PathBuf], project_root: &Path, out: &mut Vec<Artifact>) -> Result<()> {
    for (relative, path) in markdown_files(bases, project_root, "commands") {
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let front = parse_front(&source);
        let body = split_frontmatter(&source)
            .map(|(_, body)| body.to_owned())
            .unwrap_or(source);
        let target = if looks_like_pipeline(&body) {
            CanonKind::Pipeline
        } else {
            CanonKind::Skill
        };
        let mut artifact = Artifact::definition(
            relative,
            front.name.unwrap_or_else(|| file_stem(&path)),
            target,
            Fidelity::Partial,
        );
        artifact.description = front.description;
        artifact
            .notes
            .push("legacy .claude/commands entry (merged into skills v2.1.145+)".to_owned());
        out.push(artifact);
    }
    Ok(())
}

/// A body that reads as an ordered, gated procedure is a pipeline candidate.
fn looks_like_pipeline(body: &str) -> bool {
    let ordered_steps = body
        .lines()
        .filter(|line| {
            let head = line.trim_start().split('.').next().unwrap_or("");
            !head.is_empty() && head.len() <= 2 && head.chars().all(|c| c.is_ascii_digit())
        })
        .count();
    let lower = body.to_ascii_lowercase();
    let workflow_words = [
        "## stage",
        "approval gate",
        "independent review",
        "hand off",
        "pipeline",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    ordered_steps >= 3 || workflow_words
}

// --- settings.json: hooks + permissions ------------------------------------

fn read_settings(
    project_root: &Path,
    claude_dir: &Path,
    definitions: &mut Vec<Artifact>,
    config: &mut ConfigSummary,
) -> Result<()> {
    let candidates = [
        claude_dir.join("settings.json"),
        claude_dir.join("settings.local.json"),
        project_root.join(".claude/settings.json"),
        project_root.join(".claude/settings.local.json"),
        claude_dir.join("hooks/hooks.json"),
    ];
    let mut seen = BTreeSet::new();
    for path in candidates {
        if !seen.insert(path.clone()) {
            continue;
        }
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let relative = rel_file(project_root, &path);
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&source) {
            parse_hooks(&relative, &value, definitions);
            summarize_permissions(&relative, &value, config);
        }
    }
    Ok(())
}

const GEMINI_HOOK_EVENTS: &[(&str, &str)] = &[
    ("SessionStart", "session-start"),
    ("BeforeTool", "pre-tool-use"),
    ("AfterTool", "post-tool-use"),
    ("SessionEnd", "session-end"),
];

fn parse_hooks(relative: &str, value: &serde_json::Value, out: &mut Vec<Artifact>) {
    parse_grouped_hooks(relative, value, MAPPABLE_HOOK_EVENTS, &BTreeSet::new(), out);
}

fn parse_gemini_hooks(relative: &str, value: &serde_json::Value, out: &mut Vec<Artifact>) {
    if value
        .pointer("/hooksConfig/enabled")
        .and_then(|v| v.as_bool())
        == Some(false)
        || value.pointer("/hooks/enabled").and_then(|v| v.as_bool()) == Some(false)
        || value
            .pointer("/tools/enableHooks")
            .and_then(|v| v.as_bool())
            == Some(false)
    {
        return;
    }
    let disabled: BTreeSet<String> = [
        value.pointer("/hooksConfig/disabled"),
        value.pointer("/hooks/disabled"),
    ]
    .into_iter()
    .flatten()
    .filter_map(|v| v.as_array())
    .flatten()
    .filter_map(|v| v.as_str().map(str::to_owned))
    .collect();
    parse_grouped_hooks(relative, value, GEMINI_HOOK_EVENTS, &disabled, out);
}

fn parse_grouped_hooks(
    relative: &str,
    value: &serde_json::Value,
    event_map: &[(&str, &str)],
    disabled: &BTreeSet<String>,
    out: &mut Vec<Artifact>,
) {
    let Some(hooks) = value.get("hooks").and_then(|value| value.as_object()) else {
        return;
    };
    for (event, groups) in hooks {
        if matches!(event.as_str(), "disableAllHooks" | "enabled" | "disabled") {
            continue;
        }
        let Some(groups) = groups.as_array() else {
            continue;
        };
        parse_grouped_event(relative, event, groups, event_map, "", disabled, out);
    }
}

fn parse_grouped_event(
    relative: &str,
    event: &str,
    groups: &[serde_json::Value],
    event_map: &[(&str, &str)],
    name_prefix: &str,
    disabled: &BTreeSet<String>,
    out: &mut Vec<Artifact>,
) {
    let mapped = event_map
        .iter()
        .find(|(name, _)| *name == event)
        .map(|(_, canon)| *canon);
    let mut seq = 0;
    for group in groups {
        let matcher = group.get("matcher").and_then(|v| v.as_str()).unwrap_or("");
        for hook in group
            .get("hooks")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if hook
                .get("name")
                .and_then(|v| v.as_str())
                .is_some_and(|name| disabled.contains(name))
                || hook
                    .get("command")
                    .and_then(|v| v.as_str())
                    .is_some_and(|command| disabled.contains(command))
            {
                continue;
            }
            let index = seq;
            seq += 1;
            push_hook_handler(
                relative,
                event,
                index,
                hook,
                matcher,
                mapped,
                name_prefix,
                out,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_hook_handler(
    relative: &str,
    event: &str,
    index: usize,
    hook: &serde_json::Value,
    matcher: &str,
    mapped: Option<&str>,
    name_prefix: &str,
    out: &mut Vec<Artifact>,
) {
    let hook_type = hook
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("command");
    let (target, fidelity, note) = match (mapped, hook_type) {
        (Some(canon_event), "command") => (
            Some(CanonKind::Policy),
            Fidelity::Partial,
            format!("event {event} → {canon_event}; author mode, argv command, failure posture"),
        ),
        (Some(_), other) => (
            None,
            Fidelity::Manual,
            format!("hook type `{other}` has no canon equivalent"),
        ),
        (None, _) => (
            None,
            Fidelity::Manual,
            format!(
                "event {event} is outside the four canon lifecycle events; reproduce as tooling if needed"
            ),
        ),
    };
    let mut artifact = Artifact {
        source: relative.to_owned(),
        name: format!("{name_prefix}{event}[{index}]"),
        target,
        fidelity,
        description: None,
        tools: Vec::new(),
        notes: vec![note],
        claude_only_fields: Vec::new(),
    };
    if !matcher.is_empty() {
        artifact
            .notes
            .push(format!("matcher `{matcher}` → match-tools glob"));
    }
    out.push(artifact);
}

fn summarize_permissions(relative: &str, value: &serde_json::Value, config: &mut ConfigSummary) {
    let Some(permissions) = value.get("permissions").and_then(|v| v.as_object()) else {
        return;
    };
    let touched = ["allow", "deny", "ask"].iter().any(|bucket| {
        permissions
            .get(*bucket)
            .and_then(|v| v.as_array())
            .is_some()
    });
    if touched && !config.sources.iter().any(|s| s == relative) {
        config.sources.push(relative.to_owned());
    }
    if let Some(allow) = permissions.get("allow").and_then(|v| v.as_array()) {
        for rule in allow.iter().filter_map(|v| v.as_str()) {
            config.allow += 1;
            *config.allow_by_prefix.entry(prefix_of(rule)).or_default() += 1;
        }
    }
    if let Some(deny) = permissions.get("deny").and_then(|v| v.as_array()) {
        for rule in deny.iter().filter_map(|v| v.as_str()) {
            config.deny += 1;
            if !config.deny_rules.iter().any(|r| r == rule) {
                config.deny_rules.push(rule.to_owned());
            }
            if is_standing_denial(rule) && !config.gate_candidates.iter().any(|r| r == rule) {
                config.gate_candidates.push(rule.to_owned());
            }
        }
    }
    if let Some(ask) = permissions.get("ask").and_then(|v| v.as_array()) {
        config.ask += ask.iter().filter_map(|v| v.as_str()).count();
    }
}

/// The tool family a permission rule grants, e.g. `Bash(...)` → `Bash`.
fn prefix_of(rule: &str) -> String {
    if let Some(name) = rule.split(['(', ':']).next() {
        if name.starts_with("mcp__") {
            return "mcp".to_owned();
        }
        if !name.is_empty() {
            return name.to_owned();
        }
    }
    "other".to_owned()
}

/// Deny rules that read like real standing-denial policy worth a base gate.
fn is_standing_denial(rule: &str) -> bool {
    let lower = rule.to_ascii_lowercase();
    [
        "push",
        "pr create",
        "pull_request",
        "force",
        "--force",
        "reset --hard",
        "rm -rf",
        "create_pull",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

// --- instructions (CLAUDE.md & rules) --------------------------------------

fn read_instructions(project_root: &Path, claude_dir: &Path, out: &mut Vec<Artifact>) {
    let mut seen = BTreeSet::new();
    for path in [project_root.join("CLAUDE.md"), claude_dir.join("CLAUDE.md")] {
        if !seen.insert(path.clone()) {
            continue;
        }
        let is_safe_file = if let Ok(rel) = path.strip_prefix(project_root) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            crate::integrity::probe_relative_path(project_root, &rel_str)
                .is_ok_and(|s| matches!(s, crate::integrity::RelativePathState::RegularFile))
        } else {
            is_regular_file_no_link(&path)
        };
        if !is_safe_file {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let bytes = meta.len();
        let mut artifact = Artifact::definition(
            rel_file(project_root, &path),
            "CLAUDE.md".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        );
        artifact.notes.push(format!(
            "{bytes} bytes of prose; split into durable rules and reference knowledge (resolve @imports)"
        ));
        out.push(artifact);
    }

    for path in files_with_ext(project_root, &claude_dir.join("rules"), &["md"]) {
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let front = parse_front(&source);
        let mut artifact = Artifact::definition(
            rel_file(project_root, &path),
            front.name.unwrap_or_else(|| file_stem(&path)),
            CanonKind::Rule,
            Fidelity::Native,
        );
        artifact.description = front.description;
        out.push(artifact);
    }
}

// --- multi-harness readers (Cursor, Codex, Copilot, .agents/skills) --------

fn read_cursor_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let cursor_dir = project_root.join(".cursor");

    let cursorrules_path = project_root.join(".cursorrules");
    if is_regular_file_no_link(&cursorrules_path) {
        found = true;
        out.push(Artifact::definition(
            ".cursorrules".to_owned(),
            ".cursorrules".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    if is_regular_dir_no_link(&cursor_dir) {
        for path in files_with_ext(project_root, &cursor_dir.join("rules"), &["mdc", "md"]) {
            found = true;
            let Some(source) = read_safe_subfile(project_root, &path) else {
                continue;
            };
            let front = parse_front(&source);
            let mut artifact = Artifact::definition(
                rel_file(project_root, &path),
                front.name.unwrap_or_else(|| file_stem(&path)),
                CanonKind::Rule,
                Fidelity::Native,
            );
            artifact.description = front.description;
            out.push(artifact);
        }
        for path in files_with_ext(project_root, &cursor_dir.join("agents"), &["md"]) {
            found = true;
            let Some(source) = read_safe_subfile(project_root, &path) else {
                continue;
            };
            let front = parse_front(&source);
            let tools = front
                .extra
                .get("tools")
                .map(yaml_string_list)
                .unwrap_or_default();
            let mut artifact = Artifact::definition(
                rel_file(project_root, &path),
                front.name.unwrap_or_else(|| file_stem(&path)),
                CanonKind::Agent,
                Fidelity::Native,
            );
            artifact.description = front.description;
            artifact.tools = tools;
            out.push(artifact);
        }
        if read_skill_dir(&cursor_dir.join("skills"), project_root, out)? {
            found = true;
        }
        let hooks_path = cursor_dir.join("hooks.json");
        if let Some(source) = read_safe_subfile(project_root, &hooks_path) {
            found = true;
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&source) {
                parse_cursor_hooks(&rel_file(project_root, &hooks_path), &value, out);
            }
        }
    }
    Ok(found)
}

fn parse_cursor_hooks(relative: &str, value: &serde_json::Value, out: &mut Vec<Artifact>) {
    let Some(hooks) = value.get("hooks").and_then(|v| v.as_object()) else {
        return;
    };
    const CURSOR_EVENTS: &[(&str, &str)] = &[
        ("sessionStart", "session-start"),
        ("beforeShellExecution", "pre-tool-use"),
        ("afterShellExecution", "post-tool-use"),
        ("sessionEnd", "session-end"),
    ];
    for (event, entries) in hooks {
        let Some(entries) = entries.as_array() else {
            continue;
        };
        let mapped = CURSOR_EVENTS
            .iter()
            .find(|(name, _)| name == event)
            .map(|(_, canon)| *canon);
        for (index, entry) in entries.iter().enumerate() {
            let has_command = entry.get("command").and_then(|v| v.as_str()).is_some()
                || entry.get("hooks").and_then(|v| v.as_array()).is_some();
            if !has_command {
                continue;
            }
            let (target, fidelity, note) = match mapped {
                Some(canon_event) => (
                    Some(CanonKind::Policy),
                    Fidelity::Partial,
                    format!("Cursor event {event} -> {canon_event}"),
                ),
                None => (
                    None,
                    Fidelity::Manual,
                    format!("Cursor event {event} is outside canonical lifecycle events"),
                ),
            };
            let mut artifact = Artifact {
                source: relative.to_owned(),
                name: format!("{event}[{index}]"),
                target,
                fidelity,
                description: None,
                tools: Vec::new(),
                notes: vec![note],
                claude_only_fields: Vec::new(),
            };
            if let Some(matcher) = entry.get("matcher").and_then(|v| v.as_str()) {
                artifact.notes.push(format!("matcher `{matcher}`"));
            }
            out.push(artifact);
        }
    }
}

struct CodexScan {
    codex_dir_found: bool,
    agents_md_found: bool,
}

fn read_codex_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<CodexScan> {
    let mut scan = CodexScan {
        codex_dir_found: false,
        agents_md_found: false,
    };
    let agents_md = project_root.join("AGENTS.md");
    if is_regular_file_no_link(&agents_md) {
        scan.agents_md_found = true;
        out.push(Artifact::definition(
            "AGENTS.md".to_owned(),
            "AGENTS.md".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    let codex_dir = project_root.join(".codex");
    if is_regular_dir_no_link(&codex_dir) {
        for path in files_with_ext(project_root, &codex_dir.join("agents"), &["toml"]) {
            scan.codex_dir_found = true;
            let Some(source) = read_safe_subfile(project_root, &path) else {
                continue;
            };
            let Ok(parsed) = toml::from_str::<toml::Value>(&source) else {
                continue;
            };
            let name = parsed
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| file_stem(&path));
            let mut artifact = Artifact::definition(
                rel_file(project_root, &path),
                name,
                CanonKind::Agent,
                Fidelity::Native,
            );
            artifact.description = parsed
                .get("description")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            out.push(artifact);
        }
        let hooks_path = codex_dir.join("hooks.json");
        if let Some(source) = read_safe_subfile(project_root, &hooks_path) {
            scan.codex_dir_found = true;
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&source) {
                parse_hooks(&rel_file(project_root, &hooks_path), &value, out);
            }
        }
        for path in files_with_ext(project_root, &codex_dir.join("rules"), &["rules"]) {
            scan.codex_dir_found = true;
            out.push(Artifact::definition(
                rel_file(project_root, &path),
                file_stem(&path),
                CanonKind::Gate,
                Fidelity::Partial,
            ));
        }
    }
    Ok(scan)
}

fn read_copilot_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let github_dir = project_root.join(".github");
    if !is_regular_dir_no_link(&github_dir) {
        return Ok(false);
    }
    let instructions = github_dir.join("copilot-instructions.md");
    if is_regular_file_no_link(&instructions) {
        found = true;
        out.push(Artifact::definition(
            ".github/copilot-instructions.md".to_owned(),
            "copilot-instructions.md".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    for path in files_with_ext(project_root, &github_dir.join("agents"), &["md"]) {
        found = true;
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let front = parse_front(&source);
        let tools = front
            .extra
            .get("tools")
            .map(yaml_string_list)
            .unwrap_or_default();
        let name = front.name.unwrap_or_else(|| {
            file_stem(&path)
                .strip_suffix(".agent")
                .unwrap_or(&file_stem(&path))
                .to_owned()
        });
        let mut artifact = Artifact::definition(
            rel_file(project_root, &path),
            name,
            CanonKind::Agent,
            Fidelity::Native,
        );
        artifact.description = front.description;
        artifact.tools = tools;
        out.push(artifact);
    }
    for path in files_with_ext(project_root, &github_dir.join("prompts"), &["md"]) {
        found = true;
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let front = parse_front(&source);
        let stem = file_stem(&path);
        let name = stem.strip_suffix(".prompt").unwrap_or(&stem).to_owned();
        let mut artifact = Artifact::definition(
            rel_file(project_root, &path),
            name,
            CanonKind::Pipeline,
            Fidelity::Partial,
        );
        artifact.description = front.description;
        out.push(artifact);
    }
    for path in files_with_ext(project_root, &github_dir.join("hooks"), &["json"]) {
        found = true;
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&source) {
            parse_hooks(&rel_file(project_root, &path), &value, out);
        }
    }
    Ok(found)
}

fn read_gemini_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let gemini_md = project_root.join("GEMINI.md");
    if is_regular_file_no_link(&gemini_md) {
        found = true;
        out.push(Artifact::definition(
            "GEMINI.md".to_owned(),
            "GEMINI.md".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    let gemini_dir = project_root.join(".gemini");
    if is_regular_dir_no_link(&gemini_dir) {
        for path in files_with_ext(project_root, &gemini_dir.join("agents"), &["md"]) {
            found = true;
            let Some(source) = read_safe_subfile(project_root, &path) else {
                continue;
            };
            let front = parse_front(&source);
            let tools = front
                .extra
                .get("tools")
                .map(yaml_string_list)
                .unwrap_or_default();
            let mut artifact = Artifact::definition(
                rel_file(project_root, &path),
                front.name.unwrap_or_else(|| file_stem(&path)),
                CanonKind::Agent,
                Fidelity::Native,
            );
            artifact.description = front.description;
            artifact.tools = tools;
            out.push(artifact);
        }
        if read_skill_dir(&gemini_dir.join("skills"), project_root, out)? {
            found = true;
        }
        let settings_path = gemini_dir.join("settings.json");
        if let Some(source) = read_safe_subfile(project_root, &settings_path)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&source)
        {
            if value.get("hooks").is_some()
                || value.get("context").is_some()
                || value.get("mcpServers").is_some()
            {
                found = true;
            }
            parse_gemini_hooks(&rel_file(project_root, &settings_path), &value, out);
        }
    }
    Ok(found)
}

fn read_antigravity_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let agents_dir = project_root.join(".agents");
    if !is_regular_dir_no_link(&agents_dir) {
        return Ok(false);
    }

    let hooks_path = agents_dir.join("hooks.json");
    if let Some(source) = read_safe_subfile(project_root, &hooks_path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&source)
    {
        found = true;
        parse_antigravity_hooks(&rel_file(project_root, &hooks_path), &value, out);
    }

    for path in files_with_ext(project_root, &agents_dir.join("rules"), &["md"]) {
        found = true;
        let Some(source) = read_safe_subfile(project_root, &path) else {
            continue;
        };
        let front = parse_front(&source);
        let mut artifact = Artifact::definition(
            rel_file(project_root, &path),
            front.name.unwrap_or_else(|| file_stem(&path)),
            CanonKind::Rule,
            Fidelity::Native,
        );
        artifact.description = front.description;
        out.push(artifact);
    }

    let plugins_dir = agents_dir.join("plugins");
    if is_safe_subdir(project_root, &plugins_dir)
        && let Ok(entries) = fs::read_dir(&plugins_dir)
    {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if !is_regular_dir_no_link(&entry_path) {
                continue;
            }
            let manifest_path = entry_path.join("plugin.json");
            let Some(source) = read_safe_subfile(project_root, &manifest_path) else {
                continue;
            };
            found = true;
            let parsed = serde_json::from_str::<serde_json::Value>(&source).ok();
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            let name = parsed
                .as_ref()
                .and_then(|v| v.get("name").and_then(|n| n.as_str()))
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or(dir_name);
            let mut artifact = Artifact::definition(
                rel_file(project_root, &manifest_path),
                name,
                CanonKind::PackManifest,
                Fidelity::Native,
            );
            artifact.description = parsed
                .as_ref()
                .and_then(|v| v.get("description").and_then(|d| d.as_str()))
                .map(str::to_owned);
            out.push(artifact);
        }
    }

    Ok(found)
}

fn parse_antigravity_hooks(relative: &str, value: &serde_json::Value, out: &mut Vec<Artifact>) {
    let Some(root_obj) = value.as_object() else {
        return;
    };
    for (hook_name, cfg) in root_obj {
        let Some(cfg_obj) = cfg.as_object() else {
            continue;
        };
        if cfg_obj.get("enabled").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let prefix = format!("{hook_name}:");
        for (event, val) in cfg_obj {
            if event == "enabled" {
                continue;
            }
            let Some(arr) = val.as_array() else {
                continue;
            };
            match event.as_str() {
                "PreToolUse" | "PostToolUse" => {
                    parse_grouped_event(
                        relative,
                        event,
                        arr,
                        MAPPABLE_HOOK_EVENTS,
                        &prefix,
                        &BTreeSet::new(),
                        out,
                    );
                }
                "SessionStart" | "PreInvocation" | "PostInvocation" | "Stop" => {
                    let mapped = if event == "SessionStart" {
                        Some("session-start")
                    } else {
                        None
                    };
                    for (index, handler) in arr.iter().enumerate() {
                        push_hook_handler(
                            relative, event, index, handler, "", mapped, &prefix, out,
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

fn read_shared_agent_skills(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    read_skill_dir(&project_root.join(".agents/skills"), project_root, out)
}

fn read_skill_dir(
    skills_root: &Path,
    project_root: &Path,
    out: &mut Vec<Artifact>,
) -> Result<bool> {
    if !is_safe_subdir(project_root, skills_root) {
        return Ok(false);
    }
    let mut found = false;
    for entry in fs::read_dir(skills_root)
        .with_context(|| format!("cannot read {}", skills_root.display()))?
    {
        let entry = entry?;
        if !is_regular_dir_no_link(&entry.path()) {
            continue;
        }
        let skill_md = entry.path().join("SKILL.md");
        let Some(source) = read_safe_subfile(project_root, &skill_md) else {
            continue;
        };
        let relative = rel_file(project_root, &skill_md);
        if out.iter().any(|existing| existing.source == relative) {
            found = true;
            continue;
        }
        found = true;
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let (front, body) = match split_frontmatter(&source) {
            Ok((fm, body)) => (parse_front_str(fm), body.to_owned()),
            Err(_) => (ClaudeFront::empty(), source.clone()),
        };
        let target = if looks_like_pipeline(&body) {
            CanonKind::Pipeline
        } else {
            CanonKind::Skill
        };
        let fidelity = if target == CanonKind::Pipeline {
            Fidelity::Manual
        } else {
            Fidelity::Native
        };
        let mut artifact =
            Artifact::definition(relative, front.name.unwrap_or(dir_name), target, fidelity);
        artifact.description = front.description;
        out.push(artifact);
    }
    Ok(found)
}

fn files_with_ext(root: &Path, dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    if !is_safe_subdir(root, dir) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| is_regular_file_no_link(path))
        .filter(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    extensions
                        .iter()
                        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
                })
        })
        .collect();
    paths.sort();
    paths
}

// --- MCP (out of canon, D-015) ---------------------------------------------

fn read_mcp(
    project_root: &Path,
    claude_dir: &Path,
    plugin: &Option<PluginInfo>,
    config: &mut ConfigSummary,
) {
    if let Some(plugin) = plugin {
        for server in &plugin.mcp_servers {
            push_unique(&mut config.mcp_servers, server.clone());
        }
    }
    for path in [project_root.join(".mcp.json"), claude_dir.join(".mcp.json")] {
        if let Some(source) = read_safe_subfile(project_root, &path)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&source)
            && let Some(servers) = value.get("mcpServers").and_then(|v| v.as_object())
        {
            for server in servers.keys() {
                push_unique(&mut config.mcp_servers, server.clone());
            }
        }
    }
}

// --- capability clustering -------------------------------------------------

#[derive(Debug, Clone, Default)]
struct BaseHealth {
    present: bool,
    valid: bool,
    has_gates: bool,
    issue: Option<String>,
    generated_paths: BTreeSet<String>,
}

fn inspect_base_health(project_root: &Path) -> BaseHealth {
    match crate::integrity::probe_relative_path(project_root, ".base/base.toml") {
        Ok(crate::integrity::RelativePathState::Missing) => return BaseHealth::default(),
        Ok(crate::integrity::RelativePathState::LinkOrReparse(at)) => {
            return BaseHealth {
                present: true,
                valid: false,
                has_gates: false,
                issue: Some(format!("`{at}` traverses a symlink or reparse point")),
                generated_paths: BTreeSet::new(),
            };
        }
        Ok(crate::integrity::RelativePathState::RegularFile) => {}
        Ok(_) => {
            return BaseHealth {
                present: true,
                valid: false,
                has_gates: false,
                issue: Some(".base/base.toml is not a regular file".to_owned()),
                generated_paths: BTreeSet::new(),
            };
        }
        Err(_) => {
            return BaseHealth {
                present: true,
                valid: false,
                has_gates: false,
                issue: Some("cannot stat .base/base.toml".to_owned()),
                generated_paths: BTreeSet::new(),
            };
        }
    }
    let Some(raw) = crate::integrity::read_safe_relative_file(project_root, ".base/base.toml")
        .ok()
        .flatten()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    else {
        return BaseHealth {
            present: true,
            valid: false,
            has_gates: false,
            issue: Some("cannot read .base/base.toml".to_owned()),
            generated_paths: BTreeSet::new(),
        };
    };
    let doc_value: Option<toml::Value> = toml::from_str(&raw).ok();
    let mut generated_paths: BTreeSet<String> = doc_value
        .as_ref()
        .and_then(|v| v.get("generated"))
        .and_then(toml::Value::as_table)
        .map(|tbl| tbl.keys().map(|k| k.replace('\\', "/")).collect())
        .unwrap_or_default();
    if generated_paths.is_empty()
        && let Ok(Some(lock)) = crate::config::Lockfile::load(project_root)
    {
        generated_paths = lock
            .generated
            .keys()
            .map(|k| k.replace('\\', "/"))
            .collect();
    }

    let config = match crate::config::Config::load_for_audit(project_root) {
        Ok(cfg) => cfg,
        Err(err) => {
            return BaseHealth {
                present: true,
                valid: false,
                has_gates: false,
                issue: Some(err.to_string()),
                generated_paths,
            };
        }
    };
    let has_gates = !config.gates.is_empty();
    let generated_paths: BTreeSet<String> = config
        .generated
        .keys()
        .map(|k| k.replace('\\', "/"))
        .collect();
    if config.generated.is_empty() {
        return BaseHealth {
            present: true,
            valid: false,
            has_gates,
            issue: Some("no generated surfaces recorded; run `base sync`".to_owned()),
            generated_paths,
        };
    }
    let mut drifted = 0usize;
    let mut missing = 0usize;
    for (rel, expected) in &config.generated {
        match crate::integrity::read_safe_relative_file(project_root, rel) {
            Ok(Some(bytes)) => {
                if crate::integrity::generated_digest(&bytes) != *expected {
                    drifted += 1;
                }
            }
            Ok(None) => {
                if fs::symlink_metadata(project_root.join(rel)).is_ok() {
                    drifted += 1;
                } else {
                    missing += 1;
                }
            }
            Err(_) => drifted += 1,
        }
    }
    for pack in &config.packs {
        if crate::pack::verify_installed(project_root, pack).is_err() {
            return BaseHealth {
                present: true,
                valid: false,
                has_gates,
                issue: Some(format!(
                    "vendored pack `{}` failed SHA-256 verification",
                    pack.id
                )),
                generated_paths,
            };
        }
    }
    if drifted > 0 || missing > 0 {
        return BaseHealth {
            present: true,
            valid: false,
            has_gates,
            issue: Some(format!(
                "{drifted} drifted and {missing} missing generated surface(s); run `base sync`"
            )),
            generated_paths,
        };
    }
    BaseHealth {
        present: true,
        valid: true,
        has_gates,
        issue: None,
        generated_paths,
    }
}

fn is_regular_file_no_link(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| !crate::integrity::is_link_or_reparse_point(&m) && m.is_file())
}

fn is_regular_dir_no_link(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| !crate::integrity::is_link_or_reparse_point(&m) && m.is_dir())
}

fn is_safe_subdir(root: &Path, dir: &Path) -> bool {
    if dir == root {
        return is_regular_dir_no_link(dir);
    }
    let Ok(rel) = dir.strip_prefix(root) else {
        return is_regular_dir_no_link(dir);
    };
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    crate::integrity::probe_relative_path(root, &rel_str)
        .is_ok_and(|state| matches!(state, crate::integrity::RelativePathState::RegularDir))
}

fn read_safe_subfile(root: &Path, path: &Path) -> Option<String> {
    if let Ok(rel) = path.strip_prefix(root) {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        return crate::integrity::read_safe_relative_file(root, &rel_str)
            .ok()
            .flatten()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    }
    read_utf8_no_link(path)
}

fn read_utf8_no_link(path: &Path) -> Option<String> {
    let bytes = crate::integrity::read_regular_no_link(path)
        .ok()
        .flatten()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn is_generated_source(source: &str, generated_paths: &BTreeSet<String>) -> bool {
    if generated_paths.is_empty() {
        return false;
    }
    let normalized = source.replace('\\', "/");
    let base_path = normalized.split('#').next().unwrap_or(&normalized);
    generated_paths.contains(base_path)
}

fn fidelity_rank(fidelity: Fidelity) -> u8 {
    match fidelity {
        Fidelity::Native => 3,
        Fidelity::Partial => 2,
        Fidelity::Manual => 1,
        Fidelity::OutOfCanon => 0,
    }
}

fn canon_kind_key(kind: Option<CanonKind>) -> u8 {
    match kind {
        Some(CanonKind::PackManifest) => 1,
        Some(CanonKind::Agent) => 2,
        Some(CanonKind::Skill) => 3,
        Some(CanonKind::Pipeline) => 4,
        Some(CanonKind::Policy) => 5,
        Some(CanonKind::Rule) => 6,
        Some(CanonKind::Gate) => 7,
        None => 0,
    }
}

/// Collapses multi-target projections tracked in `.base/base.toml`'s `[generated]`
/// manifest so Base-managed repos are scored once per canonical capability rather than
/// multiplied across `.claude/`, `.codex/`, `.github/`, and `.cursor/`.
fn deduplicate_base_generated(
    definitions: Vec<Artifact>,
    generated_paths: &BTreeSet<String>,
) -> Vec<Artifact> {
    if generated_paths.is_empty() {
        return definitions;
    }
    let mut kept = Vec::new();
    let mut seen_generated: BTreeMap<(u8, String), (usize, u8)> = BTreeMap::new();
    for mut def in definitions {
        if !is_generated_source(&def.source, generated_paths) {
            kept.push(def);
            continue;
        }
        let rank = fidelity_rank(def.fidelity);
        def.claude_only_fields.clear();
        if def.fidelity != Fidelity::OutOfCanon {
            def.fidelity = Fidelity::Native;
        }
        let key = (canon_kind_key(def.target), def.name.clone());
        if let Some(&(idx, best_rank)) = seen_generated.get(&key) {
            if rank > best_rank {
                kept[idx] = def;
                seen_generated.insert(key, (idx, rank));
            }
        } else {
            let idx = kept.len();
            seen_generated.insert(key, (idx, rank));
            kept.push(def);
        }
    }
    kept
}

/// Group near-duplicate definitions so over-fragmentation is visible. Clusters by
/// shared name affix and by near-identical tool sets. Signals only — the redesign
/// decides what to consolidate.
fn cluster_definitions(
    definitions: &[Artifact],
    generated_paths: &BTreeSet<String>,
) -> Vec<Cluster> {
    let agents: Vec<&Artifact> = definitions
        .iter()
        .filter(|d| {
            d.target == Some(CanonKind::Agent) && !is_generated_source(&d.source, generated_paths)
        })
        .collect();
    let mut clusters = Vec::new();

    // Affix families (e.g. `security-*`, `*-expert`) with 3+ members.
    let mut by_prefix: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_suffix: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for agent in &agents {
        let parts: Vec<&str> = agent.name.split('-').collect();
        if parts.len() >= 2 {
            by_prefix
                .entry(parts[0].to_owned())
                .or_default()
                .push(agent.name.clone());
            by_suffix
                .entry(parts[parts.len() - 1].to_owned())
                .or_default()
                .push(agent.name.clone());
        }
    }
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    for (affix, members, kind) in by_prefix
        .into_iter()
        .map(|(a, m)| (a, m, "prefix"))
        .chain(by_suffix.into_iter().map(|(a, m)| (a, m, "suffix")))
    {
        if members.len() < 3 {
            continue;
        }
        // Prefer the larger family when an agent could sit in two.
        if members.iter().all(|m| claimed.contains(m)) {
            continue;
        }
        for m in &members {
            claimed.insert(m.clone());
        }
        let label = if kind == "prefix" {
            format!("{affix}-*")
        } else {
            format!("*-{affix}")
        };
        clusters.push(Cluster {
            kind: "agent".to_owned(),
            label: label.clone(),
            members: members.clone(),
            note: format!(
                "{} agents share the `{label}` name family — likely one capability; consolidate into a role + domain knowledge or a single gated pipeline",
                members.len()
            ),
        });
    }

    // Near-identical tool sets among 3+ agents (redundant scanners/experts).
    let mut tool_groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for agent in &agents {
        if agent.tools.is_empty() {
            continue;
        }
        let mut sorted = agent.tools.clone();
        sorted.sort();
        sorted.dedup();
        tool_groups
            .entry(sorted.join(","))
            .or_default()
            .push(agent.name.clone());
    }
    for (tools, members) in tool_groups {
        if members.len() >= 3 {
            clusters.push(Cluster {
                kind: "agent".to_owned(),
                label: format!("shared-tools[{tools}]"),
                members: members.clone(),
                note: format!(
                    "{} agents declare identical tools — near-duplicates; a strong consolidation candidate",
                    members.len()
                ),
            });
        }
    }

    // Overall fragmentation signal.
    if agents.len() > 8 {
        clusters.push(Cluster {
            kind: "summary".to_owned(),
            label: "fragmentation".to_owned(),
            members: Vec::new(),
            note: format!(
                "{} agents is high for one system — assume the source is over-fragmented and design a minimal role set (analyst / implementer / reviewer + only genuinely distinct specialists)",
                agents.len()
            ),
        });
    }
    clusters
}

// --- content classification ------------------------------------------------

fn classify_content(claude_dir: &Path, project_root: &Path) -> (Vec<DirRollup>, usize) {
    let scan_root = if is_safe_subdir(project_root, claude_dir) {
        claude_dir
    } else {
        return (Vec::new(), 0);
    };
    let mut rollups = Vec::new();
    let mut files_scanned = 0;
    let Ok(entries) = fs::read_dir(scan_root) else {
        return (rollups, 0);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let entry_path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&entry_path)
            && crate::integrity::is_link_or_reparse_point(&meta)
        {
            continue;
        }
        let is_plugin_root = scan_root == project_root;
        if file_type.is_dir() {
            if DEFINITION_DIRS.contains(&name.as_str())
                || name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "build" | "venv" | "vendor"
                )
                || (is_plugin_root
                    && matches!(
                        name.as_str(),
                        "src" | "tests" | "docs" | "examples" | "showcase"
                    ))
            {
                continue;
            }
            let prefix = if is_plugin_root {
                name.clone()
            } else {
                format!(".claude/{name}")
            };
            let (rollup, scanned) = rollup_dir(&entry_path, &name, &prefix);
            files_scanned += scanned;
            rollups.push(rollup);
        } else if file_type.is_file() {
            if matches!(
                name.as_str(),
                "settings.json" | "settings.local.json" | "CLAUDE.md" | ".gitignore" | ".mcp.json"
            ) || (is_plugin_root
                && (name.starts_with("README")
                    || name.starts_with("LICENSE")
                    || name.starts_with("CHANGELOG")
                    || matches!(
                        Path::new(&name).extension().and_then(|e| e.to_str()),
                        Some("toml" | "lock" | "json" | "svg" | "png" | "jpg" | "ico")
                    )))
            {
                continue;
            }
            files_scanned += 1;
            let category = classify_file(&name, dir_hint(&name).unwrap_or(Category::Unclassified));
            let display_path = if is_plugin_root {
                name.clone()
            } else {
                format!(".claude/{name}")
            };
            rollups.push(DirRollup {
                path: display_path,
                category,
                files: 1,
                bytes: entry.metadata().map(|m| m.len()).unwrap_or(0),
                samples: Vec::new(),
                note: category_note(category, 1, &[]),
            });
        }
    }
    (rollups, files_scanned)
}

fn rollup_dir(dir: &Path, name: &str, display_prefix: &str) -> (DirRollup, usize) {
    let hint = dir_hint(name);
    let mut counts: BTreeMap<Category, usize> = BTreeMap::new();
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut samples = Vec::new();
    for entry in WalkDir::new(dir)
        .follow_links(false)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| {
            e.file_name() != ".git"
                && e.file_name() != "node_modules"
                && fs::symlink_metadata(e.path())
                    .is_ok_and(|m| !crate::integrity::is_link_or_reparse_point(&m))
        })
        .flatten()
    {
        if !is_regular_file_no_link(entry.path()) {
            continue;
        }
        files += 1;
        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
        let fname = entry.file_name().to_string_lossy();
        let category = classify_file(&fname, hint.unwrap_or(Category::Unclassified));
        *counts.entry(category).or_default() += 1;
        if samples.len() < 3
            && let Ok(rel) = entry.path().strip_prefix(dir)
        {
            samples.push(format!(
                "{name}/{}",
                rel.to_string_lossy().replace('\\', "/")
            ));
        }
    }
    let primary = hint
        .filter(|_| files > 0)
        .or_else(|| counts.iter().max_by_key(|(_, n)| **n).map(|(c, _)| *c))
        .unwrap_or(Category::Unclassified);
    let breakdown: Vec<(Category, usize)> = counts.into_iter().collect();
    (
        DirRollup {
            path: display_prefix.to_owned(),
            category: primary,
            files,
            bytes,
            samples,
            note: category_note(primary, files, &breakdown),
        },
        files,
    )
}

/// Top-level directory names that strongly imply a content category.
fn dir_hint(name: &str) -> Option<Category> {
    let n = name.to_ascii_lowercase();
    const KNOWLEDGE: &[&str] = &[
        "memory",
        "learnings",
        "learning",
        "investigations",
        "data",
        "guide",
        "guides",
        "specs",
        "spec",
        "plans",
        "planning",
        "research",
        "features",
        "knowledge",
        "reference",
        "references",
        "notes",
        "glossary",
        "estimates",
        "docs",
    ];
    const STATE: &[&str] = &[
        "ado",
        "audit",
        "handoff",
        "handoffs",
        "implementations",
        "timesheet",
        "sessions",
        "state",
        "runs",
        "history",
        "tasks",
        "workitems",
        "work-items",
        "cache",
        "mirror",
    ];
    const TOOLING: &[&str] = &[
        "tools",
        "tool",
        "scripts",
        "script",
        "spe",
        "powershell",
        "ps",
        "bin",
        "vendor",
        "lib",
        "hooks",
        "mcp",
        "utils",
        "tmp",
        "temp",
        "workflows",
    ];
    const GENERATED: &[&str] = &[
        "reports",
        "report",
        "security-scans",
        "scans",
        "quality",
        "smoke",
        "solution-design",
        "solution-designs",
        "output",
        "out",
        "dist",
        "generated",
        "artifacts",
        "showcase",
        "design",
        "v2",
    ];
    if KNOWLEDGE.contains(&n.as_str()) {
        Some(Category::Knowledge)
    } else if STATE.contains(&n.as_str()) {
        Some(Category::State)
    } else if TOOLING.contains(&n.as_str()) {
        Some(Category::Tooling)
    } else if GENERATED.contains(&n.as_str()) {
        Some(Category::Generated)
    } else {
        None
    }
}

fn classify_file(name: &str, fallback: Category) -> Category {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jsonl" => Category::State,
        "ps1" | "psm1" | "sh" | "mjs" | "cjs" | "py" | "bat" | "cmd" => Category::Tooling,
        "html" | "htm" | "css" | "png" | "jpg" | "jpeg" | "svg" | "pdf" | "xlsx" | "lock" => {
            Category::Generated
        }
        "md" | "mdx" | "txt" => {
            if fallback == Category::Unclassified {
                Category::Knowledge
            } else {
                fallback
            }
        }
        _ => fallback,
    }
}

fn category_note(category: Category, files: usize, breakdown: &[(Category, usize)]) -> String {
    let base = match category {
        Category::Knowledge => {
            "durable knowledge — carry the still-true parts as authored knowledge"
        }
        Category::State => "runtime state — rebuild in base work/runs/state, do not copy bytes",
        Category::Tooling => {
            "scripts/tooling — out of canon (D-015); reproduce only if a capability"
        }
        Category::Generated => "generated artifacts — out of scope; regenerate, do not migrate",
        Category::Unclassified => "unclassified — review before deciding",
    };
    let noun = if files == 1 { "file" } else { "files" };
    if breakdown.len() > 1 {
        let mix: Vec<String> = breakdown
            .iter()
            .map(|(c, n)| format!("{n} {}", category_word(*c)))
            .collect();
        format!("{files} {noun} ({}); {base}", mix.join(", "))
    } else {
        format!("{files} {noun}; {base}")
    }
}

fn category_word(category: Category) -> &'static str {
    match category {
        Category::Knowledge => "knowledge",
        Category::State => "state",
        Category::Tooling => "tooling",
        Category::Generated => "generated",
        Category::Unclassified => "unclassified",
    }
}

// --- helpers ---------------------------------------------------------------

impl ClaudeFront {
    fn empty() -> Self {
        Self {
            name: None,
            description: None,
            extra: BTreeMap::new(),
        }
    }
}

fn parse_front(source: &str) -> ClaudeFront {
    match split_frontmatter(source) {
        Ok((fm, _)) => parse_front_str(fm),
        Err(_) => ClaudeFront::empty(),
    }
}

fn parse_front_str(frontmatter: &str) -> ClaudeFront {
    serde_yaml::from_str(frontmatter).unwrap_or_else(|_| ClaudeFront::empty())
}

fn yaml_string_list(value: &serde_yaml::Value) -> Vec<String> {
    match value {
        serde_yaml::Value::String(s) => s
            .split([',', ' ', '\n'])
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .map(|t| t.to_owned())
            .collect(),
        serde_yaml::Value::Sequence(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// Return `(relative_path, absolute_path)` for every `*.md` directly under
/// `<base>/<kind>` for each candidate base.
fn markdown_files(bases: &[PathBuf], project_root: &Path, kind: &str) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for base in dedup(bases) {
        let dir = base.join(kind);
        if !is_safe_subdir(project_root, &dir) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_regular_file_no_link(&path) {
                continue;
            }
            if path.extension().and_then(|v| v.to_str()) != Some("md") {
                continue;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let base_rel = rel(project_root, &base);
            let rel_path = if base_rel == "." {
                format!("{kind}/{name}")
            } else {
                format!("{base_rel}/{kind}/{name}")
            };
            found.push((rel_path, path.clone()));
        }
    }
    found
}

fn dedup(bases: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    bases
        .iter()
        .filter(|b| seen.insert((*b).clone()))
        .cloned()
        .collect()
}

/// A source label for a base directory relative to the project root.
fn rel(project_root: &Path, base: &Path) -> String {
    if base == project_root {
        ".".to_owned()
    } else {
        base.strip_prefix(project_root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| ".claude".to_owned())
    }
}

fn rel_file(project_root: &Path, path: &Path) -> String {
    path.strip_prefix(project_root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}

fn display(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn push_unique(list: &mut Vec<String>, value: String) {
    if !list.contains(&value) {
        list.push(value);
    }
}

fn non_portable_fields(
    extra: &BTreeMap<String, serde_yaml::Value>,
    portable: &[&str],
) -> Vec<String> {
    extra
        .keys()
        .filter(|key| !portable.contains(&key.as_str()))
        .cloned()
        .collect()
}

// Ord for Category so it can key a BTreeMap during rollup.
impl PartialOrd for Category {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Category {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

// --- canonical migration scaffolding --------------------------------------

pub fn slugify_canon_id(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.len() > 64 {
        out.truncate(64);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() || crate::config::validate_id(&out, "definition").is_err() {
        None
    } else {
        Some(out)
    }
}

fn skill_collision_id(base: &str) -> Option<String> {
    let suffix = "-skill";
    let max_prefix = 64usize.saturating_sub(suffix.len());
    let mut stem = base;
    if stem.len() > max_prefix {
        stem = &stem[..max_prefix];
    }
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() {
        return None;
    }
    let candidate = format!("{stem}{suffix}");
    if crate::config::validate_id(&candidate, "skill").is_ok() {
        Some(candidate)
    } else {
        None
    }
}

fn is_root_overlay_rule(source_rel: &str) -> bool {
    matches!(
        source_rel,
        "CLAUDE.md"
            | ".claude/CLAUDE.md"
            | "AGENTS.md"
            | "GEMINI.md"
            | ".github/copilot-instructions.md"
            | ".cursor/rules/base.mdc"
            | ".cursorrules"
            | ".claude/rules/base.md"
            | ".agents/rules/base.md"
    )
}

fn has_generated_banner(raw: &str) -> bool {
    raw.lines()
        .take(5)
        .any(|line| line.contains("generated by base sync"))
}

fn clean_portable_rel(raw: &str) -> Option<&str> {
    let mut trimmed = raw.trim().split('#').next().unwrap_or("").trim();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
    {
        return None;
    }
    let path = Path::new(trimmed);
    if path
        .components()
        .any(|comp| !matches!(comp, std::path::Component::Normal(_)))
    {
        return None;
    }
    Some(trimmed)
}

fn resolve_safe_source_path(source_root: &Path, rel_str: &str) -> Option<PathBuf> {
    let rel = clean_portable_rel(rel_str)?;
    let mut current = source_root.to_path_buf();
    for component in Path::new(rel).components() {
        let std::path::Component::Normal(part) = component else {
            return None;
        };
        current.push(part);
        let meta = fs::symlink_metadata(&current).ok()?;
        if crate::integrity::is_link_or_reparse_point(&meta) {
            return None;
        }
    }
    if fs::symlink_metadata(&current)
        .ok()
        .is_some_and(|m| m.is_file() && !crate::integrity::is_link_or_reparse_point(&m))
    {
        Some(current)
    } else {
        None
    }
}

fn ensure_safe_out_dir(dir: &Path) -> Result<()> {
    if dir.as_os_str().is_empty()
        || dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        anyhow::bail!("unsafe scaffold output directory {}", dir.display());
    }
    // Walk up only to the deepest existing ancestor; reject if that ancestor is itself a symlink/reparse point.
    let mut existing = dir.to_path_buf();
    let mut to_create = Vec::new();
    loop {
        match fs::symlink_metadata(&existing) {
            Ok(meta) => {
                if crate::integrity::is_link_or_reparse_point(&meta) || !meta.is_dir() {
                    anyhow::bail!(
                        "refusing to write scaffold output through symlink/reparse point or non-directory {}",
                        existing.display()
                    );
                }
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = existing.file_name().map(std::ffi::OsStr::to_os_string) else {
                    break;
                };
                to_create.push(name);
                let Some(parent) = existing.parent() else {
                    break;
                };
                existing = parent.to_path_buf();
            }
            Err(err) => return Err(err.into()),
        }
    }
    for segment in to_create.into_iter().rev() {
        existing.push(segment);
        fs::create_dir(&existing)
            .with_context(|| format!("cannot create {}", existing.display()))?;
    }
    Ok(())
}

fn ensure_safe_dir_under(base_root: &Path, target: &Path) -> Result<()> {
    let Ok(rel) = target.strip_prefix(base_root) else {
        anyhow::bail!(
            "refusing to create directory {} outside {}",
            target.display(),
            base_root.display()
        );
    };
    let mut cur = base_root.to_path_buf();
    for part in rel.components() {
        let std::path::Component::Normal(seg) = part else {
            anyhow::bail!("unsafe directory component in {}", target.display());
        };
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if crate::integrity::is_link_or_reparse_point(&meta) || !meta.is_dir() {
                    anyhow::bail!(
                        "refusing to traverse symlink/reparse point or non-directory {}",
                        cur.display()
                    );
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&cur).with_context(|| format!("cannot create {}", cur.display()))?;
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

fn format_yaml_doc<T: Serialize>(meta: &T, body: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(meta)?;
    let clean_yaml = yaml.trim_start_matches("---\n").trim_end();
    let clean_body = body.trim();
    if clean_body.is_empty() {
        Ok(format!(
            "---\n{clean_yaml}\n---\n\nMigrated instructions.\n"
        ))
    } else {
        Ok(format!("---\n{clean_yaml}\n---\n\n{clean_body}\n"))
    }
}

fn extract_rule_paths(raw: &str) -> Vec<String> {
    let clean = raw.trim_start_matches('\u{feff}');
    let Ok((fm, _)) = split_frontmatter(clean) else {
        return Vec::new();
    };
    let Ok(val) = serde_yaml::from_str::<serde_yaml::Value>(fm) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in ["paths", "globs", "applyTo"] {
        if let Some(entry) = val.get(key) {
            match entry {
                serde_yaml::Value::String(s) => {
                    for part in s.split(',') {
                        let p = part.trim();
                        if !p.is_empty()
                            && crate::config::validate_path_glob(p, "rule paths").is_ok()
                            && !out.iter().any(|existing| existing == p)
                        {
                            out.push(p.to_owned());
                        }
                    }
                }
                serde_yaml::Value::Sequence(items) => {
                    for item in items {
                        if let Some(s) = item.as_str() {
                            let p = s.trim();
                            if !p.is_empty()
                                && crate::config::validate_path_glob(p, "rule paths").is_ok()
                                && !out.iter().any(|existing| existing == p)
                            {
                                out.push(p.to_owned());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn extract_markdown_description_and_body(raw: &str, fallback_desc: &str) -> (String, String) {
    let clean = raw.trim_start_matches('\u{feff}');
    match split_frontmatter(clean) {
        Ok((fm, body)) => {
            let front = parse_front_str(fm);
            let desc = front
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .unwrap_or(fallback_desc)
                .to_owned();
            (desc, body.trim().to_owned())
        }
        Err(_) => (fallback_desc.to_owned(), clean.trim().to_owned()),
    }
}

fn extract_toml_agent_description_and_body(
    raw: &str,
    fallback_desc: &str,
) -> Result<(String, String)> {
    let parsed: toml::Value =
        toml::from_str(raw).context("cannot parse Codex agent TOML frontmatter/instructions")?;
    let desc = parsed
        .get("description")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_desc)
        .to_owned();
    let body = parsed
        .get("developer_instructions")
        .or_else(|| parsed.get("instructions"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&desc)
        .to_owned();
    Ok((desc, body))
}

fn copy_skill_resources(
    out_canon_root: &Path,
    src_skill_dir: &Path,
    dst_skill_dir: &Path,
) -> Result<()> {
    let mut seen_rel_lower = BTreeSet::new();
    let mut walker = WalkDir::new(src_skill_dir).follow_links(false).into_iter();
    while let Some(entry_res) = walker.next() {
        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if path == src_skill_dir {
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(path)
            && crate::integrity::is_link_or_reparse_point(&meta)
        {
            if meta.is_dir() {
                walker.skip_current_dir();
            }
            continue;
        }
        let Ok(rel) = path.strip_prefix(src_skill_dir) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str.eq_ignore_ascii_case("SKILL.md") {
            continue;
        }
        if !seen_rel_lower.insert(rel_str.to_ascii_lowercase()) {
            continue;
        }
        if rel
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(p) => p.to_str(),
                _ => None,
            })
            .any(|part| !crate::integrity::portable_component(part))
        {
            continue;
        }
        if entry.file_type().is_dir() {
            ensure_safe_dir_under(out_canon_root, &dst_skill_dir.join(rel))?;
        } else if entry.file_type().is_file() {
            let dest = dst_skill_dir.join(rel);
            if fs::symlink_metadata(&dest).is_ok() {
                continue;
            }
            if let Some(parent) = dest.parent() {
                ensure_safe_dir_under(out_canon_root, parent)?;
            }
            fs::copy(path, &dest).with_context(|| {
                format!(
                    "cannot copy skill resource {} -> {}",
                    path.display(),
                    dest.display()
                )
            })?;
        }
    }
    Ok(())
}

fn strip_matching_quotes(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    }
}

fn is_builtin_default_branch_push(tokens: &[String], default_branch: &str) -> bool {
    if tokens.len() < 2
        || !tokens[0].eq_ignore_ascii_case("git")
        || !tokens[1].eq_ignore_ascii_case("push")
    {
        return false;
    }
    let head_target = format!("HEAD:{default_branch}");
    tokens[2..].iter().any(|tok| {
        tok == default_branch
            || tok == &head_target
            || tok == &format!("refs/heads/{default_branch}")
    })
}

pub fn parse_security_suggestions(
    config: &ConfigSummary,
    default_branch: &str,
) -> ScaffoldSecuritySuggestions {
    let mut out = ScaffoldSecuritySuggestions::default();
    let mut seen_rules = BTreeSet::new();
    let combined = config
        .deny_rules
        .iter()
        .chain(config.gate_candidates.iter());

    for raw in combined {
        let rule = raw.trim();
        if rule.is_empty() || !seen_rules.insert(rule.to_owned()) {
            continue;
        }
        let Some((tool_part, inner)) = rule.strip_suffix(')').and_then(|s| s.split_once('('))
        else {
            out.unmapped_rules.push(rule.to_owned());
            continue;
        };
        let tool = tool_part.trim();
        let arg = strip_matching_quotes(inner);
        if arg.is_empty() {
            out.unmapped_rules.push(rule.to_owned());
            continue;
        }
        match tool {
            "Read" | "Grep" | "Glob" => {
                if crate::config::validate_path_glob(arg, "security.deny-read-paths").is_ok() {
                    push_unique(&mut out.deny_read_paths, arg.to_owned());
                } else {
                    out.unmapped_rules.push(rule.to_owned());
                }
            }
            "Edit" | "Write" | "MultiEdit" => {
                if crate::config::validate_path_glob(arg, "security.protected-paths").is_ok() {
                    push_unique(&mut out.protected_paths, arg.to_owned());
                } else {
                    out.unmapped_rules.push(rule.to_owned());
                }
            }
            "Bash" => {
                let trimmed_cmd = arg
                    .strip_suffix(" *")
                    .or_else(|| arg.strip_suffix(":*"))
                    .unwrap_or(arg)
                    .trim();
                let Ok(tokens) = shell_words::split(trimmed_cmd) else {
                    out.unmapped_rules.push(rule.to_owned());
                    continue;
                };
                if tokens.is_empty() || tokens.iter().any(|t| t.contains(['*', '?'])) {
                    out.unmapped_rules.push(rule.to_owned());
                    continue;
                }
                if is_builtin_default_branch_push(&tokens, default_branch) {
                    continue;
                }
                if crate::config::validate_deny_command(&tokens).is_ok() {
                    if !out.deny_commands.contains(&tokens) {
                        out.deny_commands.push(tokens);
                    }
                } else {
                    out.unmapped_rules.push(rule.to_owned());
                }
            }
            _ => out.unmapped_rules.push(rule.to_owned()),
        }
    }
    out
}

pub fn scaffold_canon(
    source_root: &Path,
    ingestion: &Ingestion,
    options: &ScaffoldOptions,
) -> Result<ScaffoldReport> {
    ensure_safe_out_dir(&options.out_canon_dir)?;

    let mut report = ScaffoldReport {
        output_dir: display(&options.out_canon_dir),
        security_suggestions: parse_security_suggestions(
            &ingestion.config,
            &options.default_branch,
        ),
        ..ScaffoldReport::default()
    };

    let mut used_agents = options.existing_agent_ids.clone();
    let mut used_skills = options.existing_skill_ids.clone();
    let mut used_rules = options.existing_rule_ids.clone();
    let mut seen_sources = BTreeSet::new();

    for artifact in &ingestion.definitions {
        let Some(rel_source) = clean_portable_rel(&artifact.source) else {
            report.skipped.push(SkippedScaffoldItem {
                kind: "other".to_owned(),
                name: artifact.name.clone(),
                source: artifact.source.clone(),
                reason: "unsafe or external source path".to_owned(),
            });
            continue;
        };
        if !seen_sources.insert(rel_source.to_owned()) {
            continue;
        }

        let is_skill_file = Path::new(rel_source)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "SKILL.md");
        let target_kind = match artifact.target {
            Some(CanonKind::Agent) => "agent",
            Some(CanonKind::Skill) => "skill",
            Some(CanonKind::Pipeline) if is_skill_file => "skill",
            Some(CanonKind::Rule) => {
                if is_root_overlay_rule(rel_source) {
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "rule".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: "preserved via .base/native/ overlay".to_owned(),
                    });
                    continue;
                }
                "rule"
            }
            Some(CanonKind::Pipeline) => {
                report.skipped.push(SkippedScaffoldItem {
                    kind: "pipeline".to_owned(),
                    name: artifact.name.clone(),
                    source: rel_source.to_owned(),
                    reason: "pipelines must be composed manually from stages (D-028)".to_owned(),
                });
                continue;
            }
            Some(CanonKind::Policy)
            | Some(CanonKind::Gate)
            | Some(CanonKind::PackManifest)
            | None => {
                report.skipped.push(SkippedScaffoldItem {
                    kind: "non-canon".to_owned(),
                    name: artifact.name.clone(),
                    source: rel_source.to_owned(),
                    reason: "harness hook/config/manifest is managed by config or adapters"
                        .to_owned(),
                });
                continue;
            }
        };

        let Some(src_path) = resolve_safe_source_path(source_root, rel_source) else {
            report.skipped.push(SkippedScaffoldItem {
                kind: target_kind.to_owned(),
                name: artifact.name.clone(),
                source: rel_source.to_owned(),
                reason: "missing regular file or symlink/reparse point rejected".to_owned(),
            });
            continue;
        };
        let Ok(raw) = fs::read_to_string(&src_path) else {
            report.skipped.push(SkippedScaffoldItem {
                kind: target_kind.to_owned(),
                name: artifact.name.clone(),
                source: rel_source.to_owned(),
                reason: "unreadable UTF-8 source".to_owned(),
            });
            continue;
        };
        if has_generated_banner(&raw) {
            report.skipped.push(SkippedScaffoldItem {
                kind: target_kind.to_owned(),
                name: artifact.name.clone(),
                source: rel_source.to_owned(),
                reason: "Base-generated surface skipped".to_owned(),
            });
            continue;
        }

        let Some(mut id) = slugify_canon_id(&artifact.name) else {
            report.skipped.push(SkippedScaffoldItem {
                kind: target_kind.to_owned(),
                name: artifact.name.clone(),
                source: rel_source.to_owned(),
                reason: "cannot derive valid canonical id".to_owned(),
            });
            continue;
        };

        if target_kind == "skill" && options.existing_pipeline_ids.contains(&id) {
            match skill_collision_id(&id) {
                Some(renamed) if !options.existing_pipeline_ids.contains(&renamed) => {
                    id = renamed;
                }
                _ => {
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "skill".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!("skill id `{id}` collides with a pipeline id"),
                    });
                    continue;
                }
            }
        }

        let source_token = if is_skill_file {
            Path::new(rel_source)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| rel_source.to_owned())
        } else {
            rel_source.to_owned()
        };

        let fallback_desc = format!("Migrated from {rel_source}.");
        match target_kind {
            "agent" => {
                if !used_agents.insert(id.clone()) {
                    report
                        .deduplicated
                        .push(format!("agent:{id} ({rel_source})"));
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "agent".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!(
                            "agent `{id}` already exists or was lifted from another harness"
                        ),
                    });
                    if !options.existing_agent_ids.contains(&id) {
                        push_unique(&mut report.lifted_sources, source_token);
                    }
                    continue;
                }
                let dest_rel = format!("agents/{id}.md");
                let agents_dir = options.out_canon_dir.join("agents");
                let dest_path = agents_dir.join(format!("{id}.md"));
                if fs::symlink_metadata(&dest_path).is_ok() {
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "agent".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!("destination {dest_rel} already exists"),
                    });
                    continue;
                }
                let (desc, body) = if src_path.extension().and_then(|e| e.to_str()) == Some("toml")
                {
                    match extract_toml_agent_description_and_body(&raw, &fallback_desc) {
                        Ok(pair) => pair,
                        Err(_) => {
                            report.skipped.push(SkippedScaffoldItem {
                                kind: "agent".to_owned(),
                                name: artifact.name.clone(),
                                source: rel_source.to_owned(),
                                reason: "invalid Codex agent TOML".to_owned(),
                            });
                            continue;
                        }
                    }
                } else {
                    extract_markdown_description_and_body(&raw, &fallback_desc)
                };
                let mut tools = Vec::new();
                let mut seen_tools = BTreeSet::new();
                for raw_tool in &artifact.tools {
                    for part in raw_tool.split(',') {
                        let t = part.trim();
                        if !t.is_empty()
                            && !t.chars().any(char::is_control)
                            && seen_tools.insert(t.to_owned())
                        {
                            tools.push(t.to_owned());
                        }
                    }
                }
                let meta = crate::canon::AgentMeta {
                    id: id.clone(),
                    description: artifact
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or(desc),
                    tools,
                    skills: Vec::new(),
                    access: crate::canon::AgentAccess::Inherit,
                };
                ensure_safe_dir_under(&options.out_canon_dir, &agents_dir)?;
                fs::write(&dest_path, format_yaml_doc(&meta, &body)?)
                    .with_context(|| format!("cannot write {}", dest_path.display()))?;
                push_unique(&mut report.lifted_sources, source_token);
                report.created.push(ScaffoldedItem {
                    kind: "agent".to_owned(),
                    id,
                    source: rel_source.to_owned(),
                    destination: dest_rel,
                });
            }
            "skill" => {
                if !used_skills.insert(id.clone()) {
                    report
                        .deduplicated
                        .push(format!("skill:{id} ({rel_source})"));
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "skill".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!(
                            "skill `{id}` already exists or was lifted from another harness"
                        ),
                    });
                    if !options.existing_skill_ids.contains(&id) {
                        push_unique(&mut report.lifted_sources, source_token);
                    }
                    continue;
                }
                let dest_rel = format!("skills/{id}/SKILL.md");
                let skills_root = options.out_canon_dir.join("skills");
                let dest_dir = skills_root.join(&id);
                let dest_path = dest_dir.join("SKILL.md");
                if fs::symlink_metadata(&dest_path).is_ok() {
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "skill".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!("destination {dest_rel} already exists"),
                    });
                    continue;
                }
                let (desc, body) = extract_markdown_description_and_body(&raw, &fallback_desc);
                let meta = crate::canon::SkillMeta {
                    id: id.clone(),
                    description: artifact
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or(desc),
                };
                ensure_safe_dir_under(&options.out_canon_dir, &dest_dir)?;
                fs::write(&dest_path, format_yaml_doc(&meta, &body)?)
                    .with_context(|| format!("cannot write {}", dest_path.display()))?;
                if is_skill_file && let Some(src_dir) = src_path.parent() {
                    copy_skill_resources(&options.out_canon_dir, src_dir, &dest_dir)?;
                }
                push_unique(&mut report.lifted_sources, source_token);
                report.created.push(ScaffoldedItem {
                    kind: "skill".to_owned(),
                    id,
                    source: rel_source.to_owned(),
                    destination: dest_rel,
                });
            }
            "rule" => {
                if !used_rules.insert(id.clone()) {
                    report
                        .deduplicated
                        .push(format!("rule:{id} ({rel_source})"));
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "rule".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!(
                            "rule `{id}` already exists or was lifted from another harness"
                        ),
                    });
                    if !options.existing_rule_ids.contains(&id) {
                        push_unique(&mut report.lifted_sources, source_token);
                    }
                    continue;
                }
                let dest_rel = format!("rules/{id}.md");
                let rules_dir = options.out_canon_dir.join("rules");
                let dest_path = rules_dir.join(format!("{id}.md"));
                if fs::symlink_metadata(&dest_path).is_ok() {
                    report.skipped.push(SkippedScaffoldItem {
                        kind: "rule".to_owned(),
                        name: artifact.name.clone(),
                        source: rel_source.to_owned(),
                        reason: format!("destination {dest_rel} already exists"),
                    });
                    continue;
                }
                let (desc, body) = extract_markdown_description_and_body(&raw, &fallback_desc);
                let paths = if id == "base" {
                    Vec::new()
                } else {
                    extract_rule_paths(&raw)
                };
                let meta = crate::canon::RuleMeta {
                    id: id.clone(),
                    description: artifact
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or(desc),
                    paths,
                };
                ensure_safe_dir_under(&options.out_canon_dir, &rules_dir)?;
                fs::write(&dest_path, format_yaml_doc(&meta, &body)?)
                    .with_context(|| format!("cannot write {}", dest_path.display()))?;
                push_unique(&mut report.lifted_sources, source_token);
                report.created.push(ScaffoldedItem {
                    kind: "rule".to_owned(),
                    id,
                    source: rel_source.to_owned(),
                    destination: dest_rel,
                });
            }
            _ => {}
        }
    }

    if !report.created.is_empty() {
        crate::canon::Canon::load_pack_dir(&options.out_canon_dir, "migration-scaffold")
            .context("scaffolded canon definitions failed schema validation")?;
    }

    Ok(report)
}

// --- fleet baseline diffing ------------------------------------------------

pub fn load_fleet_baseline(path: &Path) -> Result<FleetIngestion> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("cannot read fleet baseline {}", path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("invalid fleet baseline JSON at {}", path.display()))
}

pub fn diff_fleet(
    baseline: &FleetIngestion,
    current: &FleetIngestion,
    baseline_label: &str,
) -> FleetDiff {
    let base_map: BTreeMap<&str, &FleetRepoSummary> = baseline
        .repos
        .iter()
        .map(|repo| (repo.relative_path.as_str(), repo))
        .collect();
    let cur_map: BTreeMap<&str, &FleetRepoSummary> = current
        .repos
        .iter()
        .map(|repo| (repo.relative_path.as_str(), repo))
        .collect();
    let error_paths: BTreeSet<&str> = current
        .errors
        .iter()
        .map(|err| err.relative_path.as_str())
        .collect();

    let mut improved = Vec::new();
    let mut regressed = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut scan_errors = Vec::new();
    let mut unchanged_count = 0usize;

    for cur_repo in &current.repos {
        if let Some(base_repo) = base_map.get(cur_repo.relative_path.as_str()) {
            let delta =
                i16::from(cur_repo.scorecard.overall) - i16::from(base_repo.scorecard.overall);
            let lost_governance = base_repo.base_managed && !cur_repo.base_managed;
            let gained_governance = !base_repo.base_managed && cur_repo.base_managed;
            let entry = FleetRepoDelta {
                relative_path: cur_repo.relative_path.clone(),
                baseline_overall: base_repo.scorecard.overall,
                current_overall: cur_repo.scorecard.overall,
                delta,
                baseline_grade: base_repo.scorecard.grade.clone(),
                current_grade: cur_repo.scorecard.grade.clone(),
                baseline_managed: base_repo.base_managed,
                current_managed: cur_repo.base_managed,
            };
            if delta < 0 || lost_governance {
                regressed.push(entry);
            } else if delta > 0 || gained_governance {
                improved.push(entry);
            } else {
                unchanged_count += 1;
            }
        } else {
            added.push(cur_repo.relative_path.clone());
        }
    }

    for base_repo in &baseline.repos {
        if !cur_map.contains_key(base_repo.relative_path.as_str()) {
            if error_paths.contains(base_repo.relative_path.as_str()) {
                scan_errors.push(base_repo.relative_path.clone());
            } else {
                removed.push(base_repo.relative_path.clone());
            }
        }
    }

    regressed.sort_by(|a, b| {
        a.delta
            .cmp(&b.delta)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });
    improved.sort_by(|a, b| {
        b.delta
            .cmp(&a.delta)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });
    added.sort();
    removed.sort();
    scan_errors.sort();

    let overall_delta = i16::from(current.average_overall) - i16::from(baseline.average_overall);
    let sprawl_delta = i16::from(current.average_sprawl) - i16::from(baseline.average_sprawl);
    let portability_delta =
        i16::from(current.average_portability) - i16::from(baseline.average_portability);
    let governance_delta =
        i16::from(current.average_governance) - i16::from(baseline.average_governance);
    let coverage_delta = i16::from(current.coverage_pct) - i16::from(baseline.coverage_pct);
    let governed_delta = current.governed_count as i64 - baseline.governed_count as i64;
    let has_regression = !regressed.is_empty() || overall_delta < 0 || coverage_delta < 0;

    FleetDiff {
        baseline_path: baseline_label.replace('\\', "/"),
        overall_delta,
        sprawl_delta,
        portability_delta,
        governance_delta,
        coverage_delta,
        governed_delta,
        improved,
        regressed,
        added,
        removed,
        scan_errors,
        unchanged_count,
        has_regression,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// A deliberately over-fragmented, noisy source — the case the reader must
    /// understand: a `security-*` family with identical tools, a big allowlist,
    /// and bespoke knowledge/state/tooling dirs.
    fn messy_fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for n in ["injection", "crypto", "ssrf", "auth-bypass"] {
            write(
                &root.join(format!(".claude/agents/security-{n}.md")),
                &format!(
                    "---\nname: security-{n}\ndescription: Scan for {n}.\ntools: Read, Grep, Glob\n---\n\nScan.\n"
                ),
            );
        }
        write(
            &root.join(".claude/agents/implementer.md"),
            "---\nname: implementer\ndescription: Build changes.\ntools: Read, Edit, Bash\n---\n\nBuild.\n",
        );
        write(
            &root.join(".claude/skills/pickup/SKILL.md"),
            "---\nname: pickup\ndescription: Resume.\n---\n\nRun context.\n",
        );
        let allow: Vec<String> = (0..50).map(|i| format!("\"Bash(cmd{i} *)\"")).collect();
        write(
            &root.join(".claude/settings.json"),
            &format!(
                "{{\n  \"permissions\": {{ \"allow\": [{}], \"deny\": [\"Bash(git push * main*)\", \"Read(secret)\"] }},\n  \"hooks\": {{ \"PreToolUse\": [ {{ \"matcher\": \"Bash\", \"hooks\": [ {{ \"type\": \"command\", \"command\": \"guard\" }} ] }} ], \"Stop\": [ {{ \"hooks\": [ {{ \"type\": \"command\", \"command\": \"x\" }} ] }} ] }}\n}}",
                allow.join(", ")
            ),
        );
        write(
            &root.join(".claude/memory/glossary.md"),
            "# Terms\n\nDA Core = ...\n",
        );
        write(
            &root.join(".claude/memory/patterns.md"),
            "# Patterns\n\nHelix ...\n",
        );
        write(&root.join(".claude/ado/items-cache.json"), "{}\n");
        write(&root.join(".claude/audit/2026/01/01.jsonl"), "{\"ts\":1}\n");
        write(&root.join(".claude/tools/sync.ps1"), "Write-Host hi\n");
        write(&root.join(".claude/reports/scan.html"), "<html></html>\n");
        dir
    }

    #[test]
    fn permissions_are_summarized_not_enumerated() {
        let dir = messy_fixture();
        let ing = ingest(dir.path()).unwrap();
        assert_eq!(ing.config.allow, 50);
        assert_eq!(ing.config.deny, 2);
        // The allowlist is ONE summary, not 50 definitions.
        assert!(
            ing.definitions.len() < 20,
            "definitions flooded: {}",
            ing.definitions.len()
        );
        assert_eq!(ing.config.allow_by_prefix.get("Bash"), Some(&50));
        // Only the push deny is a standing-denial gate candidate.
        assert!(
            ing.config
                .gate_candidates
                .iter()
                .any(|r| r.contains("push"))
        );
        assert!(
            !ing.config
                .gate_candidates
                .iter()
                .any(|r| r.contains("secret"))
        );
    }

    #[test]
    fn over_fragmentation_surfaces_as_a_cluster() {
        let dir = messy_fixture();
        let ing = ingest(dir.path()).unwrap();
        // The four security agents share tools → a redundancy cluster.
        assert!(
            ing.clusters
                .iter()
                .any(|c| c.label.starts_with("security-") || c.label.starts_with("shared-tools")),
            "no consolidation signal in {:?}",
            ing.clusters.iter().map(|c| &c.label).collect::<Vec<_>>()
        );
    }

    #[test]
    fn bespoke_dirs_are_classified_by_content_type() {
        let dir = messy_fixture();
        let ing = ingest(dir.path()).unwrap();
        let cat = |p: &str| ing.content.iter().find(|d| d.path == p).map(|d| d.category);
        assert_eq!(cat(".claude/memory"), Some(Category::Knowledge));
        assert_eq!(cat(".claude/ado"), Some(Category::State));
        assert_eq!(cat(".claude/audit"), Some(Category::State));
        assert_eq!(cat(".claude/tools"), Some(Category::Tooling));
        assert_eq!(cat(".claude/reports"), Some(Category::Generated));
    }

    #[test]
    fn smart_root_accepts_the_claude_dir_directly() {
        let dir = messy_fixture();
        // Point at the .claude directory itself — settings.json must still be found.
        let ing = ingest(&dir.path().join(".claude")).unwrap();
        assert_eq!(ing.config.allow, 50);
        assert!(
            ing.definitions
                .iter()
                .any(|d| d.target == Some(CanonKind::Agent))
        );
    }

    #[test]
    fn plugin_manifest_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            &root.join(".claude-plugin/plugin.json"),
            r#"{ "name": "mck", "version": "1.2.0", "description": "Client system" }"#,
        );
        write(
            &root.join("agents/analyst.md"),
            "---\nname: analyst\ndescription: Analyze.\n---\n\nAnalyze.\n",
        );
        let ing = ingest(root).unwrap();
        assert_eq!(ing.source_kind, SourceKind::Plugin);
        assert_eq!(ing.plugin.as_ref().unwrap().name.as_deref(), Some("mck"));
        assert!(
            ing.definitions
                .iter()
                .any(|d| d.target == Some(CanonKind::PackManifest))
        );
        assert!(ing.definitions.iter().any(|d| d.name == "analyst"));
    }

    #[test]
    fn pipeline_heuristic_flags_multi_step_bodies() {
        assert!(looks_like_pipeline(
            "1. do this\n2. then this\n3. finally this\n"
        ));
        assert!(looks_like_pipeline("## Stage one\nwork\n"));
        assert!(!looks_like_pipeline("Just run one command.\n"));
    }

    #[test]
    fn multi_harness_sources_are_discovered_and_scored() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            &root.join(".cursor/rules/base.mdc"),
            "---\ndescription: Cursor rule\nalwaysApply: true\n---\n\nKeep tests passing.\n",
        );
        write(
            &root.join(".cursor/hooks.json"),
            r#"{"version":1,"hooks":{"beforeShellExecution":[{"command":"base __hook pre-tool"}]}}"#,
        );
        write(
            &root.join(".github/agents/reviewer.agent.md"),
            "---\nname: reviewer\ndescription: Review code\ntools: [read, search]\n---\n\nReview.\n",
        );
        let ing = ingest(root).unwrap();
        assert_eq!(ing.source_kind, SourceKind::MultiHarness);
        assert_eq!(ing.harnesses, vec!["copilot", "cursor"]);
        assert!(ing.content.is_empty());
        assert!(ing.scorecard.overall > 0);
        assert!(!ing.scorecard.findings.is_empty());
    }

    #[test]
    fn base_managed_repo_scores_grade_a_without_cross_target_sprawl() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let claude_rules = "# CLAUDE\nRules.\n";
        let agents_rules = "# AGENTS\nRules.\n";
        let cursor_rules = "---\ndescription: Base rules\nalwaysApply: true\n---\n\nRules.\n";
        let claude_hooks = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"base __hook pre-tool"}]}]}}"#;
        let cursor_hooks = r#"{"version":1,"hooks":{"beforeShellExecution":[{"command":"base __hook pre-tool"}]}}"#;
        let skill = "---\nname: fix\ndescription: Fix pipeline\n---\n\n1. Diagnose\n2. Fix\n";

        write(&root.join("CLAUDE.md"), claude_rules);
        write(&root.join("AGENTS.md"), agents_rules);
        write(&root.join(".cursor/rules/base.mdc"), cursor_rules);
        write(&root.join(".claude/skills/fix/SKILL.md"), skill);
        write(&root.join(".agents/skills/fix/SKILL.md"), skill);
        write(&root.join(".cursor/skills/fix/SKILL.md"), skill);
        write(&root.join(".claude/settings.json"), claude_hooks);
        write(&root.join(".cursor/hooks.json"), cursor_hooks);

        let h = |s: &str| crate::integrity::generated_digest(s.as_bytes());
        let mut generated = format!(
            "\"CLAUDE.md\" = \"{}\"\n\"AGENTS.md\" = \"{}\"\n\".cursor/rules/base.mdc\" = \"{}\"\n\".claude/skills/fix/SKILL.md\" = \"{}\"\n\".agents/skills/fix/SKILL.md\" = \"{}\"\n\".cursor/skills/fix/SKILL.md\" = \"{}\"\n\".claude/settings.json\" = \"{}\"\n\".cursor/hooks.json\" = \"{}\"\n",
            h(claude_rules),
            h(agents_rules),
            h(cursor_rules),
            h(skill),
            h(skill),
            h(skill),
            h(claude_hooks),
            h(cursor_hooks),
        );
        for name in [
            "delivery-analyst",
            "delivery-implementer",
            "delivery-auditor",
        ] {
            let md = format!(
                "---\nname: {name}\ndescription: {name} agent\ntools: Read, Edit, Bash\nmodel: sonnet\n---\n\nRun.\n"
            );
            let codex = format!("name = \"{name}\"\ndescription = \"{name} agent\"\n");
            let copilot = format!(
                "---\nname: {name}\ndescription: {name} agent\ntools: [read, edit]\n---\n\nRun.\n"
            );
            write(&root.join(format!(".claude/agents/{name}.md")), &md);
            write(&root.join(format!(".codex/agents/{name}.toml")), &codex);
            write(
                &root.join(format!(".github/agents/{name}.agent.md")),
                &copilot,
            );
            write(&root.join(format!(".cursor/agents/{name}.md")), &md);
            generated.push_str(&format!(
                "\".claude/agents/{name}.md\" = \"{}\"\n\".codex/agents/{name}.toml\" = \"{}\"\n\".github/agents/{name}.agent.md\" = \"{}\"\n\".cursor/agents/{name}.md\" = \"{}\"\n",
                h(&md),
                h(&codex),
                h(&copilot),
                h(&md),
            ));
        }
        write(
            &root.join(".base/base.toml"),
            &format!(
                "version = 2\ntargets = [\"claude\", \"codex\", \"copilot\", \"cursor\"]\n\n[generated]\n{generated}"
            ),
        );

        let ing = ingest(root).unwrap();
        assert!(
            ing.clusters.is_empty(),
            "unexpected clusters: {:?}",
            ing.clusters
        );
        assert_eq!(ing.summary.agents, 3);
        assert_eq!(ing.scorecard.grade, "A");
        assert_eq!(ing.scorecard.sprawl, 100);
        assert_eq!(ing.scorecard.portability, 100);
        assert_eq!(ing.scorecard.governance, 100);
    }

    #[test]
    fn fleet_ingestion_discovers_repos_skips_nested_fixtures_and_aggregates() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();

        // Repo A: Base-managed + nested fake fixture that must NOT be double-counted.
        let repo_a = root.join("alpha-service");
        let rules = "# Rules\n";
        let builder_md =
            "---\nname: builder\ndescription: Build.\ntools: Read, Edit\n---\n\nBuild.\n";
        let builder_cursor = "---\nname: builder\ndescription: Build.\n---\n\nBuild.\n";
        let hooks = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"base __hook pre-tool"}]}]}}"#;
        let h = |s: &str| crate::integrity::generated_digest(s.as_bytes());
        write(
            &repo_a.join(".base/base.toml"),
            &format!(
                "version = 2\ntargets = [\"claude\", \"cursor\"]\n\n[generated]\n\".claude/agents/builder.md\" = \"{}\"\n\".cursor/agents/builder.md\" = \"{}\"\n\".claude/settings.json\" = \"{}\"\n\"CLAUDE.md\" = \"{}\"\n",
                h(builder_md),
                h(builder_cursor),
                h(hooks),
                h(rules),
            ),
        );
        write(&repo_a.join("CLAUDE.md"), rules);
        write(&repo_a.join(".claude/agents/builder.md"), builder_md);
        write(&repo_a.join(".cursor/agents/builder.md"), builder_cursor);
        write(&repo_a.join(".claude/settings.json"), hooks);
        write(
            &repo_a.join("tests/fixture/.claude/agents/nested-sprawl.md"),
            "---\nname: nested-sprawl\ndescription: Nested fixture.\n---\n",
        );

        // Repo B: Nested inside group folder (`platform/beta-api`), ungoverned multi-harness sprawl.
        let repo_b = root.join("platform/beta-api");
        write(&repo_b.join(".git"), "gitdir: ../.git/modules/beta-api\n");
        for i in 1..=3 {
            write(
                &repo_b.join(format!(".claude/agents/sec-{i}.md")),
                &format!("---\nname: sec-{i}\ndescription: Scan {i}.\ntools: Read, Grep\n---\n"),
            );
        }
        write(
            &repo_b.join(".cursor/rules/style.mdc"),
            "---\ndescription: Style\nalwaysApply: true\n---\n\nKeep clean.\n",
        );

        let fleet = ingest_fleet(root).unwrap();
        assert_eq!(fleet.repo_count, 2);
        assert_eq!(fleet.governed_count, 1);
        assert_eq!(fleet.ungoverned_count, 1);
        assert_eq!(fleet.coverage_pct, 50);
        // Sorted worst-first so beta-api comes before alpha-service.
        assert_eq!(fleet.repos[0].relative_path, "platform/beta-api");
        assert_eq!(fleet.repos[1].relative_path, "alpha-service");
        assert_eq!(fleet.repos[1].scorecard.grade, "A");
        assert!(fleet.average_overall > 0 && fleet.average_overall < 100);
        assert!(fleet.total_clusters >= 1);
        assert!(!fleet.top_risks.is_empty());
    }

    #[test]
    fn resolve_roots_does_not_escape_git_repo_with_commands_dir() {
        let workspace = tempfile::tempdir().unwrap();
        let parent_trap = workspace.path().join(".claude/agents");
        fs::create_dir_all(&parent_trap).unwrap();
        write(
            &parent_trap.join("parent-leak.md"),
            "---\nname: parent-leak\n---\n",
        );

        let child_repo = workspace.path().join("rust-cli");
        write(&child_repo.join(".git/HEAD"), "ref: refs/heads/main\n");
        write(&child_repo.join("src/commands/mod.rs"), "pub fn run() {}\n");
        write(&child_repo.join("commands/build.md"), "# Build command\n");

        let ing = ingest(&child_repo).unwrap();
        assert!(
            !ing.definitions.iter().any(|d| d.name == "parent-leak"),
            "leaked parent .claude definition across repo boundary: {:?}",
            ing.definitions
        );
        assert!(ing.content.is_empty());
    }

    #[test]
    fn bare_base_toml_without_valid_generated_surfaces_cannot_score_grade_a() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            &root.join(".base/base.toml"),
            "version = 2\ntargets = [\"claude\"]\n",
        );

        let ing = ingest(root).unwrap();
        assert!(!ing.harnesses.iter().any(|h| h == "base"));
        assert_ne!(ing.scorecard.grade, "A");
        assert!(
            ing.scorecard
                .findings
                .iter()
                .any(|f| f.severity == "high" && f.message.contains("verification failed"))
        );
    }

    #[test]
    fn tampered_full_base_repo_and_gateless_base_repo_cannot_score_grade_a() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let claude_rules = "# Rules\n";
        let claude_md = "---\nname: builder\ndescription: Build.\ntools: Read\n---\n\nBuild.\n";
        let claude_hooks = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"base __hook pre-tool"}]}]}}"#;
        let skill = "---\nname: fix\ndescription: Fix.\n---\n\n1. One\n2. Two\n3. Three\n";
        write(&root.join("CLAUDE.md"), claude_rules);
        write(&root.join(".claude/agents/builder.md"), claude_md);
        write(&root.join(".claude/settings.json"), claude_hooks);
        write(&root.join(".claude/skills/fix/SKILL.md"), skill);

        let h = |s: &str| crate::integrity::generated_digest(s.as_bytes());
        // 1. Drifted CLAUDE.md on an otherwise full Base repo must score well below A.
        write(
            &root.join(".base/base.toml"),
            &format!(
                "version = 2\ntargets = [\"claude\"]\n\n[generated]\n\"CLAUDE.md\" = \"{}\"\n\".claude/agents/builder.md\" = \"{}\"\n\".claude/settings.json\" = \"{}\"\n\".claude/skills/fix/SKILL.md\" = \"{}\"\n",
                h("# DIFFERENT\n"),
                h(claude_md),
                h(claude_hooks),
                h(skill),
            ),
        );
        let drifted = ingest(root).unwrap();
        assert!(!drifted.harnesses.iter().any(|h| h == "base"));
        assert!(
            drifted.scorecard.overall < 75,
            "drifted repo scored too high: {:?}",
            drifted.scorecard
        );

        // 2. Full gateless `.base/base.toml` (`gates = []` even with hooks, rules, pipelines) cannot score Grade A.
        let gate_dir = tempfile::tempdir().unwrap();
        let gr = gate_dir.path();
        let rules = "# Rules\n";
        let gate_hooks = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"base __hook pre-tool"}]}]}}"#;
        let gate_pipeline =
            "---\nname: build\ndescription: Build.\n---\n\n1. Compile\n2. Test\n3. Ship\n";
        write(&gr.join("CLAUDE.md"), rules);
        write(&gr.join(".claude/settings.json"), gate_hooks);
        write(&gr.join(".claude/skills/build/SKILL.md"), gate_pipeline);
        write(
            &gr.join(".base/base.toml"),
            &format!(
                "version = 2\ntargets = [\"claude\"]\ngates = []\n\n[generated]\n\"CLAUDE.md\" = \"{}\"\n\".claude/settings.json\" = \"{}\"\n\".claude/skills/build/SKILL.md\" = \"{}\"\n",
                h(rules),
                h(gate_hooks),
                h(gate_pipeline),
            ),
        );
        let gateless = ingest(gr).unwrap();
        assert_ne!(gateless.scorecard.grade, "A");
        assert!(
            gateless.scorecard.overall < 90,
            "gateless Base repo should fail 90+ CI gate: {:?}",
            gateless.scorecard
        );
        assert!(gateless.scorecard.findings.iter().any(|f| {
            f.message
                .contains("no standing-denial or stage-approval gates")
        }));

        // 3. Hookless Base repo (`s.policies == 0`) with valid gates & rule also cannot score Grade A.
        let hookless_dir = tempfile::tempdir().unwrap();
        let hr = hookless_dir.path();
        write(&hr.join("CLAUDE.md"), rules);
        write(&hr.join(".claude/skills/build/SKILL.md"), gate_pipeline);
        write(
            &hr.join(".base/base.toml"),
            &format!(
                "version = 2\ntargets = [\"claude\"]\n\n[generated]\n\"CLAUDE.md\" = \"{}\"\n\".claude/skills/build/SKILL.md\" = \"{}\"\n",
                h(rules),
                h(gate_pipeline),
            ),
        );
        let hookless = ingest(hr).unwrap();
        assert_ne!(hookless.scorecard.grade, "A");
        assert!(
            hookless.scorecard.overall < 90,
            "hookless Base repo should fail 90+ CI gate: {:?}",
            hookless.scorecard
        );
    }

    #[test]
    fn resolve_roots_does_not_escape_unmarked_dir_with_commands() {
        let workspace = tempfile::tempdir().unwrap();
        let parent_trap = workspace.path().join(".claude/agents");
        fs::create_dir_all(&parent_trap).unwrap();
        write(
            &parent_trap.join("parent-leak.md"),
            "---\nname: parent-leak\n---\n",
        );

        let unpacked = workspace.path().join("go-tarball");
        write(&unpacked.join("commands/build.md"), "# Build command\n");

        let ing = ingest(&unpacked).unwrap();
        assert!(
            !ing.definitions.iter().any(|d| d.name == "parent-leak"),
            "unmarked dir with commands/ must not escape to parent .claude: {:?}",
            ing.definitions
        );
    }

    #[test]
    fn gemini_and_antigravity_surfaces_are_discovered_and_deduplicated() {
        // 1. Standalone Gemini CLI repo sharing AGENTS.md should report LooseGemini (not Codex).
        let gem_dir = tempfile::tempdir().unwrap();
        let gem = gem_dir.path();
        write(&gem.join("AGENTS.md"), "# Shared Rules\n");
        write(
            &gem.join(".gemini/agents/reviewer.md"),
            "---\nname: reviewer\ndescription: Review code\ntools: [\"read_file\", \"run_shell_command\"]\n---\n\nCheck.\n",
        );
        write(
            &gem.join(".gemini/settings.json"),
            r#"{"context":{"fileName":["AGENTS.md","GEMINI.md"]},"hooksConfig":{"enabled":true,"disabled":["ignored-hook","echo unnamed-disabled"]},"hooks":{"BeforeTool":[{"matcher":"run_shell_command","hooks":[{"name":"active-hook","type":"command","command":"echo hi"},{"type":"command","command":"echo unnamed-disabled"}]}],"AfterTool":[{"matcher":"run_shell_command","hooks":[{"name":"ignored-hook","type":"command","command":"echo nope"}]}]}}"#,
        );
        let gem_ing = ingest(gem).unwrap();
        assert_eq!(gem_ing.harnesses, vec!["gemini"]);
        assert_eq!(gem_ing.source_kind, SourceKind::LooseGemini);
        assert!(
            gem_ing
                .definitions
                .iter()
                .any(|d| d.name == "reviewer" && d.target == Some(CanonKind::Agent))
        );
        assert_eq!(
            gem_ing
                .definitions
                .iter()
                .filter(|d| d.target == Some(CanonKind::Policy))
                .count(),
            1
        );
        assert!(
            gem_ing
                .definitions
                .iter()
                .any(|d| d.name == "BeforeTool[0]" && d.target == Some(CanonKind::Policy))
        );
        assert!(
            !gem_ing
                .definitions
                .iter()
                .any(|d| d.name.starts_with("AfterTool"))
        );

        let gem_disabled_dir = tempfile::tempdir().unwrap();
        write(
            &gem_disabled_dir.path().join(".gemini/settings.json"),
            r#"{"tools":{"enableHooks":false},"hooksConfig":{"enabled":false},"hooks":{"BeforeTool":[{"matcher":"run_shell_command","hooks":[{"name":"disabled-hook","type":"command","command":"echo hi"}]}]}}"#,
        );
        let gem_disabled_ing = ingest(gem_disabled_dir.path()).unwrap();
        assert!(
            !gem_disabled_ing
                .definitions
                .iter()
                .any(|d| d.target == Some(CanonKind::Policy))
        );

        // 2. Standalone Antigravity workspace should skip disabled hooks and report LooseAntigravity.
        let agy_dir = tempfile::tempdir().unwrap();
        let agy = agy_dir.path();
        write(&agy.join("AGENTS.md"), "# Shared Rules\n");
        write(
            &agy.join(".agents/rules/style.md"),
            "---\nname: style\n---\n\nStay clean.\n",
        );
        write(
            &agy.join(".agents/plugins/demo/plugin.json"),
            "{\"name\":\"demo-plugin\",\"description\":\"Demo.\"}\n",
        );
        write(
            &agy.join(".agents/hooks.json"),
            r#"{
  "active": {
    "SessionStart": [{"type":"command","command":"echo hi"}],
    "PreToolUse": [{"matcher":"run_command","hooks":[{"type":"command","command":"echo check"}]}]
  },
  "disabled-hook": {
    "enabled": false,
    "PreToolUse": [{"matcher":"*","hooks":[{"type":"command","command":"echo ignored"}]}]
  }
}"#,
        );
        let agy_ing = ingest(agy).unwrap();
        assert_eq!(agy_ing.harnesses, vec!["antigravity"]);
        assert_eq!(agy_ing.source_kind, SourceKind::LooseAntigravity);
        assert!(
            agy_ing
                .definitions
                .iter()
                .any(|d| d.name == "demo-plugin" && d.target == Some(CanonKind::PackManifest))
        );
        assert!(
            agy_ing
                .definitions
                .iter()
                .any(|d| d.name.starts_with("active:SessionStart"))
        );
        assert!(
            !agy_ing
                .definitions
                .iter()
                .any(|d| d.name.starts_with("disabled-hook:"))
        );
    }

    #[test]
    fn canonical_scaffolder_lifts_definitions_handles_edge_cases_and_security_rules() {
        assert_eq!(
            slugify_canon_id("My Complex: Agent_v2!!").as_deref(),
            Some("my-complex-agent-v2")
        );
        assert_eq!(slugify_canon_id("---"), None);

        let src_dir = tempfile::tempdir().unwrap();
        let src = src_dir.path();
        // Agent with colon/quotes/newline YAML traps + comma tools
        write(
            &src.join(".claude/agents/api-reviewer.md"),
            "---\nname: API Reviewer\ndescription: \"Checks: 'REST' & #hashes\"\ntools: Read, Grep\n---\n\nInspect endpoints.\n",
        );
        // Generated surface should be skipped automatically
        write(
            &src.join(".claude/agents/base-owned.md"),
            "<!-- generated by base sync -->\n---\nname: base-owned\ndescription: Generated.\n---\n\nBody.\n",
        );
        // Skill that collides with existing pipeline `delivery` + sibling resource file
        write(
            &src.join(".claude/skills/delivery/SKILL.md"),
            "---\nname: delivery\ndescription: Release steps.\n---\n\nStep 1: verify artifacts.\n",
        );
        write(
            &src.join(".claude/skills/delivery/scripts/check.sh"),
            "#!/bin/sh\necho ok\n",
        );
        // Duplicate skill in Cursor should deduplicate cleanly
        write(
            &src.join(".cursor/skills/delivery/SKILL.md"),
            "---\nname: delivery\ndescription: Duplicate release steps.\n---\n\nBody.\n",
        );
        // Root overlay rule skipped + custom standalone rule lifted
        write(&src.join("CLAUDE.md"), "# Team Rules\n");
        write(&src.join(".cursor/rules/base.mdc"), "# Base generated\n");
        write(
            &src.join(".cursor/rules/sql-safety.mdc"),
            "---\ndescription: Parameterize SQL: never concat strings\n---\n\nAlways bind params.\n",
        );
        write(
            &src.join(".claude/settings.json"),
            r#"{
  "permissions": {
    "deny": [
      "Read(.env*)",
      "Edit(infra/prod/**)",
      "Bash(terraform apply *)",
      "Bash(git push origin main)",
      "WebFetch(https://example.com)"
    ]
  }
}"#,
        );

        let ing = ingest(src).unwrap();
        assert_eq!(
            ing.config.deny_rules.len(),
            5,
            "all permissions.deny rules preserved"
        );

        let out_dir = tempfile::tempdir().unwrap();
        let mut options = ScaffoldOptions {
            out_canon_dir: out_dir.path().to_path_buf(),
            ..ScaffoldOptions::default()
        };
        options.existing_pipeline_ids.insert("delivery".to_owned());

        let report = scaffold_canon(src, &ing, &options).unwrap();
        assert!(
            report
                .created
                .iter()
                .any(|i| i.kind == "agent" && i.id == "api-reviewer")
        );
        assert!(
            report
                .created
                .iter()
                .any(|i| i.kind == "skill" && i.id == "delivery-skill")
        );
        assert!(
            report
                .created
                .iter()
                .any(|i| i.kind == "rule" && i.id == "sql-safety")
        );
        assert!(
            out_dir
                .path()
                .join("skills/delivery-skill/scripts/check.sh")
                .is_file()
        );
        assert!(!out_dir.path().join("agents/base-owned.md").exists());
        assert!(!out_dir.path().join("rules/claude-md.md").exists());
        assert!(!out_dir.path().join("rules/base.md").exists());
        assert_eq!(report.deduplicated.len(), 1);
        assert_eq!(report.security_suggestions.deny_read_paths, vec![".env*"]);
        assert_eq!(
            report.security_suggestions.protected_paths,
            vec!["infra/prod/**"]
        );
        assert_eq!(
            report.security_suggestions.deny_commands,
            vec![vec!["terraform".to_owned(), "apply".to_owned()]]
        );
        assert_eq!(
            report.security_suggestions.unmapped_rules,
            vec!["WebFetch(https://example.com)"]
        );
        // Validate serialized canon directly
        crate::canon::Canon::load_pack_dir(out_dir.path(), "migration-test").unwrap();
    }

    #[test]
    fn fleet_diff_detects_regressions_improvements_and_coverage_changes() {
        let dir = tempfile::tempdir().unwrap();
        let repo_a = dir.path().join("alpha");
        let repo_b = dir.path().join("beta");
        write(&repo_a.join(".claude/agents/one.md"), "# Agent\n\nBody.\n");
        write(&repo_b.join(".claude/agents/two.md"), "# Agent\n\nBody.\n");
        let base_fleet = ingest_fleet(dir.path()).unwrap();

        let snap_path = dir.path().join("baseline.json");
        fs::write(&snap_path, serde_json::to_vec_pretty(&base_fleet).unwrap()).unwrap();
        let loaded = load_fleet_baseline(&snap_path).unwrap();

        // Simulate improvement in alpha and regression (sprawl bloat) in beta + repo_c added
        let mut cur_fleet = loaded.clone();
        cur_fleet.average_overall = loaded.average_overall.saturating_sub(2);
        cur_fleet.repos[0].scorecard.overall = 90;
        cur_fleet.repos[0].scorecard.grade = "A".to_owned();
        cur_fleet.repos[0].base_managed = true;
        cur_fleet.repos[1].scorecard.overall = 40;
        cur_fleet.repos[1].scorecard.grade = "F".to_owned();
        cur_fleet.repos.push(FleetRepoSummary {
            name: "gamma".to_owned(),
            relative_path: "gamma".to_owned(),
            source_kind: SourceKind::LooseClaude,
            harnesses: vec!["claude".to_owned()],
            base_managed: false,
            summary: Summary::default(),
            scorecard: Scorecard::default(),
            cluster_count: 0,
            top_finding: None,
        });

        let diff = diff_fleet(&loaded, &cur_fleet, "baseline.json");
        assert!(diff.has_regression);
        assert_eq!(diff.improved.len(), 1);
        assert_eq!(diff.regressed.len(), 1);
        assert_eq!(diff.regressed[0].relative_path, "beta");
        assert_eq!(diff.added, vec!["gamma"]);
        assert!(diff.removed.is_empty());

        // Repo present in baseline that fails to scan is reported in scan_errors, not removed
        let mut errored_fleet = loaded.clone();
        errored_fleet.repos.retain(|r| r.relative_path != "beta");
        errored_fleet.errors.push(FleetRepoError {
            relative_path: "beta".to_owned(),
            error: "permission denied".to_owned(),
        });
        let err_diff = diff_fleet(&loaded, &errored_fleet, "baseline.json");
        assert!(err_diff.removed.is_empty());
        assert_eq!(err_diff.scan_errors, vec!["beta"]);

        // Security rule suggestions handle quotes, wildcards, and non-main default branches cleanly
        let cfg_sum = ConfigSummary {
            deny_rules: vec![
                r#"Bash("git" reset --hard)"#.to_owned(),
                r#"Bash(python -c "import os")"#.to_owned(),
                "Bash(rm -rf*)".to_owned(),
                "Bash(git push origin main)".to_owned(),
                "Bash(git push origin main-release)".to_owned(),
            ],
            ..ConfigSummary::default()
        };
        let sug_main = parse_security_suggestions(&cfg_sum, "main");
        assert!(sug_main.deny_commands.contains(&vec![
            "git".to_owned(),
            "reset".to_owned(),
            "--hard".to_owned()
        ]));
        assert!(sug_main.deny_commands.contains(&vec![
            "git".to_owned(),
            "push".to_owned(),
            "origin".to_owned(),
            "main-release".to_owned()
        ]));
        assert!(
            !sug_main
                .deny_commands
                .iter()
                .any(|c| c == &["git", "push", "origin", "main"])
        );
        assert_eq!(
            sug_main.unmapped_rules,
            vec![
                r#"Bash(python -c "import os")"#.to_owned(),
                "Bash(rm -rf*)".to_owned()
            ]
        );

        let sug_trunk = parse_security_suggestions(&cfg_sum, "trunk");
        assert!(sug_trunk.deny_commands.contains(&vec![
            "git".to_owned(),
            "push".to_owned(),
            "origin".to_owned(),
            "main".to_owned()
        ]));
    }
}
