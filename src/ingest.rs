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

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    Plugin,
    LooseClaude,
    LooseCursor,
    LooseCopilot,
    LooseCodex,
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

#[derive(Debug, Clone, Default, Serialize)]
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

#[derive(Debug, Clone, Default, Serialize)]
pub struct Scorecard {
    pub overall: u8,
    pub grade: String,
    pub sprawl: u8,
    pub portability: u8,
    pub governance: u8,
    pub findings: Vec<ScoreFinding>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScoreFinding {
    pub dimension: String,
    pub severity: String,
    pub message: String,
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
}

/// Resolve the project root and the `.claude` directory from whatever the user
/// pointed at — the project root, or the `.claude` directory itself.
fn resolve_roots(path: &Path) -> (PathBuf, PathBuf, bool) {
    // A plugin root carries its manifest; definitions sit at the root itself.
    if path.join(".claude-plugin").join("plugin.json").is_file() {
        let nested = path.join(".claude");
        let claude_dir = if nested.is_dir() {
            nested
        } else {
            path.to_path_buf()
        };
        return (path.to_path_buf(), claude_dir, false);
    }
    let nested = path.join(".claude");
    if nested.is_dir() {
        return (path.to_path_buf(), nested, false);
    }
    // Pointed at the `.claude` directory itself.
    let is_claude_dir = path.file_name().and_then(|name| name.to_str()) == Some(".claude")
        || DEFINITION_DIRS.iter().any(|kind| path.join(kind).is_dir());
    if is_claude_dir {
        let project_root = path.parent().unwrap_or(path).to_path_buf();
        return (project_root, path.to_path_buf(), true);
    }
    (path.to_path_buf(), path.to_path_buf(), false)
}

/// Understand the source system rooted at `path`.
pub fn ingest(path: &Path) -> Result<Ingestion> {
    if !path.is_dir() {
        anyhow::bail!("ingest source {} is not a directory", path.display());
    }
    let (project_root, claude_dir, direct_claude) = resolve_roots(path);

    let manifest_path = project_root.join(".claude-plugin").join("plugin.json");
    let has_plugin = manifest_path.is_file();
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
        || project_root.join(".claude").is_dir()
        || project_root.join("CLAUDE.md").is_file()
        || definitions.len() > claude_before
        || !config.is_empty()
    {
        push_unique(&mut harnesses, "claude".to_owned());
    }

    if !direct_claude {
        if read_cursor_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "cursor".to_owned());
        }
        if read_codex_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "codex".to_owned());
        }
        if read_copilot_surfaces(&project_root, &mut definitions)? {
            push_unique(&mut harnesses, "copilot".to_owned());
        }
        if read_shared_agent_skills(&project_root, &mut definitions)?
            && !harnesses.iter().any(|h| h == "codex" || h == "copilot")
        {
            push_unique(&mut harnesses, "codex".to_owned());
        }
        if project_root.join(".base/base.toml").is_file() {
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
            _ => SourceKind::LooseClaude,
        }
    };

    let generated_paths = read_base_generated_paths(&project_root);
    let clusters = cluster_definitions(&definitions, &generated_paths);
    let definitions = deduplicate_base_generated(definitions, &generated_paths);
    let scan_claude_content = has_plugin || direct_claude || project_root.join(".claude").is_dir();
    let (content, files_scanned) = if scan_claude_content {
        classify_content(&claude_dir, &project_root)
    } else {
        (Vec::new(), 0)
    };

    let ingestion = Ingestion {
        source_kind,
        harnesses,
        root: display(&project_root),
        claude_dir: display(&claude_dir),
        format_verified: FORMAT_VERIFIED.to_owned(),
        plugin,
        definitions,
        clusters,
        config,
        content,
        improvements: improvements(),
        summary: Summary::default(),
        scorecard: Scorecard::default(),
    };
    Ok(finish(ingestion, files_scanned))
}

fn finish(mut ingestion: Ingestion, files_scanned: usize) -> Ingestion {
    let mut summary = Summary {
        files_scanned,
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
    ingestion.scorecard = build_scorecard(&ingestion);
    ingestion
}

fn build_scorecard(ingestion: &Ingestion) -> Scorecard {
    let s = &ingestion.summary;
    let c = &ingestion.config;
    let has_base = ingestion.harnesses.iter().any(|h| h == "base");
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
        findings.push(ScoreFinding {
            dimension: "sprawl".to_owned(),
            severity: "medium".to_owned(),
            message: format!(
                "{} runtime state and {} generated dir(s) mixed into harness config",
                s.state_dirs, s.generated_dirs
            ),
        });
    }

    // 2. Cross-Harness Portability
    let mut portability: i32 = 100;
    if !has_base {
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
        || has_base;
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
    if has_base {
        governance += 25;
        findings.push(ScoreFinding {
            dimension: "governance".to_owned(),
            severity: "ok".to_owned(),
            message: "managed by Base canonical operating model with drift-checked surfaces"
                .to_owned(),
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
    if ingestion.definitions.is_empty() && !has_base {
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
    let grade = match overall {
        90..=100 => "A",
        80..=89 => "B",
        70..=79 => "C",
        60..=69 => "D",
        _ => "F",
    }
    .to_owned();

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
        "cross-harness output — compile once to Claude Code, Codex, GitHub Copilot, and Cursor",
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
    let source =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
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
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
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
        if !skills_root.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&skills_root)
            .with_context(|| format!("cannot read {}", skills_root.display()))?
        {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let skill_md = entry.path().join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            let relative = format!("{}/skills/{dir_name}/SKILL.md", rel(project_root, &base));
            let source = fs::read_to_string(&skill_md)
                .with_context(|| format!("cannot read {}", skill_md.display()))?;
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
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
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
        if !path.is_file() || !seen.insert(path.clone()) {
            continue;
        }
        let relative = rel_file(project_root, &path);
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&source)
            .with_context(|| format!("invalid JSON in {}", path.display()))?;
        parse_hooks(&relative, &value, definitions);
        summarize_permissions(&relative, &value, config);
    }
    Ok(())
}

fn parse_hooks(relative: &str, value: &serde_json::Value, out: &mut Vec<Artifact>) {
    let Some(hooks) = value.get("hooks").and_then(|value| value.as_object()) else {
        return;
    };
    for (event, groups) in hooks {
        if event == "disableAllHooks" {
            continue;
        }
        let mapped = MAPPABLE_HOOK_EVENTS
            .iter()
            .find(|(name, _)| name == event)
            .map(|(_, canon)| *canon);
        let Some(groups) = groups.as_array() else {
            continue;
        };
        let mut seq = 0;
        for group in groups.iter() {
            let matcher = group.get("matcher").and_then(|v| v.as_str()).unwrap_or("");
            for hook in group
                .get("hooks")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                let index = seq;
                seq += 1;
                let hook_type = hook
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("command");
                let (target, fidelity, note) = match (mapped, hook_type) {
                    (Some(canon_event), "command") => (
                        Some(CanonKind::Policy),
                        Fidelity::Partial,
                        format!(
                            "event {event} → {canon_event}; author mode, argv command, failure posture"
                        ),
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
                    name: format!("{event}[{index}]"),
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
        }
    }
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

// --- instructions (CLAUDE.md) ----------------------------------------------

fn read_instructions(project_root: &Path, claude_dir: &Path, out: &mut Vec<Artifact>) {
    let mut seen = BTreeSet::new();
    for path in [project_root.join("CLAUDE.md"), claude_dir.join("CLAUDE.md")] {
        if !path.is_file() || !seen.insert(path.clone()) {
            continue;
        }
        let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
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
}

// --- multi-harness readers (Cursor, Codex, Copilot, .agents/skills) --------

fn read_cursor_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let cursor_dir = project_root.join(".cursor");

    if project_root.join(".cursorrules").is_file() {
        found = true;
        out.push(Artifact::definition(
            ".cursorrules".to_owned(),
            ".cursorrules".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    for path in files_with_ext(&cursor_dir.join("rules"), &["mdc", "md"]) {
        found = true;
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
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
    for path in files_with_ext(&cursor_dir.join("agents"), &["md"]) {
        found = true;
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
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
    if hooks_path.is_file() {
        found = true;
        let source = fs::read_to_string(&hooks_path)
            .with_context(|| format!("cannot read {}", hooks_path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&source)
            .with_context(|| format!("invalid JSON in {}", hooks_path.display()))?;
        parse_cursor_hooks(&rel_file(project_root, &hooks_path), &value, out);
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

fn read_codex_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let agents_md = project_root.join("AGENTS.md");
    if agents_md.is_file() {
        found = true;
        out.push(Artifact::definition(
            "AGENTS.md".to_owned(),
            "AGENTS.md".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    let codex_dir = project_root.join(".codex");
    for path in files_with_ext(&codex_dir.join("agents"), &["toml"]) {
        found = true;
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let parsed: toml::Value = toml::from_str(&source)
            .with_context(|| format!("invalid TOML in {}", path.display()))?;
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
    if hooks_path.is_file() {
        found = true;
        let source = fs::read_to_string(&hooks_path)
            .with_context(|| format!("cannot read {}", hooks_path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&source)
            .with_context(|| format!("invalid JSON in {}", hooks_path.display()))?;
        parse_hooks(&rel_file(project_root, &hooks_path), &value, out);
    }
    for path in files_with_ext(&codex_dir.join("rules"), &["rules"]) {
        found = true;
        out.push(Artifact::definition(
            rel_file(project_root, &path),
            file_stem(&path),
            CanonKind::Gate,
            Fidelity::Partial,
        ));
    }
    Ok(found)
}

fn read_copilot_surfaces(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    let mut found = false;
    let github_dir = project_root.join(".github");
    let instructions = github_dir.join("copilot-instructions.md");
    if instructions.is_file() {
        found = true;
        out.push(Artifact::definition(
            ".github/copilot-instructions.md".to_owned(),
            "copilot-instructions.md".to_owned(),
            CanonKind::Rule,
            Fidelity::Manual,
        ));
    }
    for path in files_with_ext(&github_dir.join("agents"), &["md"]) {
        found = true;
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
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
    for path in files_with_ext(&github_dir.join("prompts"), &["md"]) {
        found = true;
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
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
    for path in files_with_ext(&github_dir.join("hooks"), &["json"]) {
        found = true;
        let source =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&source)
            .with_context(|| format!("invalid JSON in {}", path.display()))?;
        parse_hooks(&rel_file(project_root, &path), &value, out);
    }
    Ok(found)
}

fn read_shared_agent_skills(project_root: &Path, out: &mut Vec<Artifact>) -> Result<bool> {
    read_skill_dir(&project_root.join(".agents/skills"), project_root, out)
}

fn read_skill_dir(
    skills_root: &Path,
    project_root: &Path,
    out: &mut Vec<Artifact>,
) -> Result<bool> {
    if !skills_root.is_dir() {
        return Ok(false);
    }
    let mut found = false;
    for entry in fs::read_dir(skills_root)
        .with_context(|| format!("cannot read {}", skills_root.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let skill_md = entry.path().join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let relative = rel_file(project_root, &skill_md);
        if out.iter().any(|existing| existing.source == relative) {
            found = true;
            continue;
        }
        found = true;
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let source = fs::read_to_string(&skill_md)
            .with_context(|| format!("cannot read {}", skill_md.display()))?;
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

fn files_with_ext(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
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
        if !path.is_file() {
            continue;
        }
        if let Ok(source) = fs::read_to_string(&path)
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

fn read_base_generated_paths(project_root: &Path) -> BTreeSet<String> {
    let manifest_path = project_root.join(".base").join("base.toml");
    let Ok(raw) = fs::read_to_string(&manifest_path) else {
        return BTreeSet::new();
    };
    let Ok(doc) = toml::from_str::<toml::Value>(&raw) else {
        return BTreeSet::new();
    };
    let Some(table) = doc.get("generated").and_then(toml::Value::as_table) else {
        return BTreeSet::new();
    };
    table.keys().map(|k| k.replace('\\', "/")).collect()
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
    let scan_root = if claude_dir.is_dir() {
        claude_dir
    } else {
        project_root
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
        if file_type.is_dir() {
            if DEFINITION_DIRS.contains(&name.as_str()) || name == ".git" || name == "node_modules"
            {
                continue;
            }
            let (rollup, scanned) = rollup_dir(&entry.path(), &name);
            files_scanned += scanned;
            rollups.push(rollup);
        } else if file_type.is_file() {
            if matches!(
                name.as_str(),
                "settings.json" | "settings.local.json" | "CLAUDE.md" | ".gitignore" | ".mcp.json"
            ) {
                continue;
            }
            files_scanned += 1;
            let category = classify_file(&name, dir_hint(&name).unwrap_or(Category::Unclassified));
            rollups.push(DirRollup {
                path: format!(".claude/{name}"),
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

fn rollup_dir(dir: &Path, name: &str) -> (DirRollup, usize) {
    let hint = dir_hint(name);
    let mut counts: BTreeMap<Category, usize> = BTreeMap::new();
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut samples = Vec::new();
    for entry in WalkDir::new(dir)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| e.file_name() != ".git" && e.file_name() != "node_modules")
        .flatten()
    {
        if !entry.file_type().is_file() {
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
            path: format!(".claude/{name}"),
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
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|v| v.to_str()) != Some("md") {
                continue;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            found.push((
                format!("{}/{kind}/{name}", rel(project_root, &base)),
                path.clone(),
            ));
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
        write(
            &root.join(".base/base.toml"),
            r#"version = 2
targets = ["claude", "codex", "copilot", "cursor"]

[generated]
"CLAUDE.md" = "h1"
"AGENTS.md" = "h2"
".cursor/rules/base.mdc" = "h3"
".claude/agents/delivery-analyst.md" = "h4"
".codex/agents/delivery-analyst.toml" = "h5"
".github/agents/delivery-analyst.agent.md" = "h6"
".cursor/agents/delivery-analyst.md" = "h7"
".claude/agents/delivery-implementer.md" = "h8"
".codex/agents/delivery-implementer.toml" = "h9"
".github/agents/delivery-implementer.agent.md" = "h10"
".cursor/agents/delivery-implementer.md" = "h11"
".claude/agents/delivery-auditor.md" = "h12"
".codex/agents/delivery-auditor.toml" = "h13"
".github/agents/delivery-auditor.agent.md" = "h14"
".cursor/agents/delivery-auditor.md" = "h15"
".claude/skills/fix/SKILL.md" = "h16"
".agents/skills/fix/SKILL.md" = "h17"
".cursor/skills/fix/SKILL.md" = "h18"
".claude/settings.json" = "h19"
".cursor/hooks.json" = "h20"
"#,
        );
        write(&root.join("CLAUDE.md"), "# CLAUDE\nRules.\n");
        write(&root.join("AGENTS.md"), "# AGENTS\nRules.\n");
        write(
            &root.join(".cursor/rules/base.mdc"),
            "---\ndescription: Base rules\nalwaysApply: true\n---\n\nRules.\n",
        );
        for name in [
            "delivery-analyst",
            "delivery-implementer",
            "delivery-auditor",
        ] {
            let md = format!(
                "---\nname: {name}\ndescription: {name} agent\ntools: Read, Edit, Bash\nmodel: sonnet\n---\n\nRun.\n"
            );
            write(&root.join(format!(".claude/agents/{name}.md")), &md);
            write(
                &root.join(format!(".codex/agents/{name}.toml")),
                &format!("name = \"{name}\"\ndescription = \"{name} agent\"\n"),
            );
            write(
                &root.join(format!(".github/agents/{name}.agent.md")),
                &format!(
                    "---\nname: {name}\ndescription: {name} agent\ntools: [read, edit]\n---\n\nRun.\n"
                ),
            );
            write(&root.join(format!(".cursor/agents/{name}.md")), &md);
        }
        let skill = "---\nname: fix\ndescription: Fix pipeline\n---\n\n1. Diagnose\n2. Fix\n";
        write(&root.join(".claude/skills/fix/SKILL.md"), skill);
        write(&root.join(".agents/skills/fix/SKILL.md"), skill);
        write(&root.join(".cursor/skills/fix/SKILL.md"), skill);
        write(
            &root.join(".claude/settings.json"),
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"base __hook pre-tool"}]}]}}"#,
        );
        write(
            &root.join(".cursor/hooks.json"),
            r#"{"version":1,"hooks":{"beforeShellExecution":[{"command":"base __hook pre-tool"}]}}"#,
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
}
