use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const CONFIG_SCHEMA_V2: u32 = 2;
pub const CONFIG_SCHEMA_V3: u32 = 3;
pub const CONFIG_SCHEMA_V4: u32 = 4;
pub const LOCKFILE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_version")]
    pub version: u32,
    /// Semver range for the Base compiler/runtime that owns this repository contract.
    #[serde(
        rename = "requires-base",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_base: Option<String>,
    #[serde(default = "default_targets")]
    pub targets: Vec<Target>,
    #[serde(default = "default_branch")]
    pub default_branch: String,
    #[serde(default = "default_gates")]
    pub gates: Vec<Gate>,
    /// Declarative runtime security guardrails enforced by `base __hook pre-tool` and sandboxes.
    #[serde(default, skip_serializing_if = "SecurityPolicy::is_empty")]
    pub security: SecurityPolicy,
    /// Declarative asymmetric trust policy for DSSE receipts, verifiers, approvals, and signed packs.
    #[serde(default, skip_serializing_if = "TrustPolicy::is_empty")]
    pub trust: TrustPolicy,
    /// Declarative vendor-neutral MCP server definitions compiled to native harness configs (no secrets).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp: BTreeMap<String, McpServerConfig>,
    /// Declarative Forge/SCM guardrail contract verified against branch protection / rulesets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scm: Option<ScmPolicy>,
    /// Context-budget thresholds audited by `base check`.
    #[serde(default, skip_serializing_if = "ContextBudget::is_empty")]
    pub context: ContextBudget,
    /// Ordered, repository-vendored composition layers. Later packs win by canonical ID.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packs: Vec<PackRecord>,
    /// In schema v2, serialized inline; in schema v3, stored in `.base/base.lock`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generated: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observe: Option<ObserveConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet: Option<FleetConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<BudgetConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<RegistryConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ObserveConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_days: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redact_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pricing: BTreeMap<String, ModelPricing>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ModelPricing {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct FleetConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orgs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_ttl_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RunConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_runner: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runners: BTreeMap<String, RunRunner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_tiers: Option<RiskTiers>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RunRunner {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RiskTiers {
    #[serde(default)]
    pub low: Vec<String>,
    #[serde(default)]
    pub high: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct BudgetConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wall_minutes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct RegistryConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_signed: Option<bool>,
}

/// Machine-owned integrity lockfile stored at `.base/base.lock` for schema `version = 3`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lockfile {
    #[serde(default = "default_lockfile_version")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub packs: BTreeMap<String, LockedPack>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generated: BTreeMap<String, String>,
}

impl Default for Lockfile {
    fn default() -> Self {
        Self {
            version: LOCKFILE_VERSION,
            packs: BTreeMap::new(),
            generated: BTreeMap::new(),
        }
    }
}

impl Lockfile {
    pub fn path(project_root: &Path) -> PathBuf {
        project_root.join(".base/base.lock")
    }

    pub fn to_toml_string(&self) -> Result<String> {
        let mut out = String::from("# generated by base — DO NOT EDIT BY HAND\n\n");
        let body = toml::to_string_pretty(self).context("cannot serialize base lockfile")?;
        out.push_str(&body);
        Ok(out)
    }

    pub fn load(project_root: &Path) -> Result<Option<Self>> {
        match crate::integrity::probe_relative_path(project_root, ".base/base.lock")? {
            crate::integrity::RelativePathState::Missing => return Ok(None),
            crate::integrity::RelativePathState::LinkOrReparse(at) => {
                bail!(
                    "refusing to follow symlink or reparse point {}",
                    project_root.join(at).display()
                );
            }
            crate::integrity::RelativePathState::RegularFile => {}
            _ => bail!(".base/base.lock exists and is not a regular file"),
        }
        let path = Self::path(project_root);
        let source = crate::integrity::read_to_string_no_link(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let lock: Self = toml::from_str(&source)
            .with_context(|| format!("invalid TOML in {}", path.display()))?;
        if lock.version != LOCKFILE_VERSION {
            bail!(
                "unsupported base lockfile version {}; expected {}",
                lock.version,
                LOCKFILE_VERSION
            );
        }
        for (rel, hash) in &lock.generated {
            crate::integrity::validate_relative_path(rel, "lockfile generated path")?;
            if !crate::integrity::is_sha256(hash) {
                bail!("lockfile has invalid SHA-256 for generated path `{rel}`");
            }
        }
        for (pack_id, locked) in &lock.packs {
            validate_id(pack_id, "locked pack")?;
            semver::Version::parse(&locked.version)
                .with_context(|| format!("locked pack `{pack_id}` has invalid semantic version"))?;
            for (path, hash) in &locked.files {
                crate::integrity::validate_relative_path(path, "pack file path")?;
                if !crate::integrity::is_sha256(hash) {
                    bail!("locked pack `{pack_id}` has invalid SHA-256 for `{path}`");
                }
            }
        }
        Ok(Some(lock))
    }

    pub fn save(&self, project_root: &Path) -> Result<()> {
        let path = Self::path(project_root);
        if let crate::integrity::RelativePathState::LinkOrReparse(at) =
            crate::integrity::probe_relative_path(project_root, ".base/base.lock")?
        {
            bail!(
                "refusing to overwrite symlink or reparse point {}",
                project_root.join(at).display()
            );
        }
        let source = self.to_toml_string()?;
        atomic_write_text(&path, &source, "base lockfile")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LockedPack {
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_key_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    pub files: BTreeMap<String, String>,
}

/// Intent-only representation of `.base/base.toml` written in schema `version = 3`.
#[derive(Debug, Serialize)]
struct ConfigIntentV3<'a> {
    version: u32,
    #[serde(rename = "requires-base", skip_serializing_if = "Option::is_none")]
    requires_base: &'a Option<String>,
    targets: &'a [Target],
    default_branch: &'a str,
    gates: &'a [Gate],
    #[serde(skip_serializing_if = "SecurityPolicy::is_empty")]
    security: &'a SecurityPolicy,
    #[serde(skip_serializing_if = "TrustPolicy::is_empty")]
    trust: &'a TrustPolicy,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    mcp: &'a BTreeMap<String, McpServerConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scm: &'a Option<ScmPolicy>,
    #[serde(skip_serializing_if = "ContextBudget::is_empty")]
    context: &'a ContextBudget,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    packs: Vec<PackIntentV3<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    observe: &'a Option<ObserveConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fleet: &'a Option<FleetConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    run: &'a Option<RunConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget: &'a Option<BudgetConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    registry: &'a Option<RegistryConfig>,
}

#[derive(Debug, Serialize)]
struct PackIntentV3<'a> {
    id: &'a str,
    version: &'a str,
    description: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: &'a Option<String>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    git_ref: &'a Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: default_version(),
            requires_base: Some(default_base_requirement()),
            targets: default_targets(),
            default_branch: default_branch(),
            gates: default_gates(),
            security: SecurityPolicy::default(),
            trust: TrustPolicy::default(),
            mcp: BTreeMap::new(),
            scm: None,
            context: ContextBudget::default(),
            packs: Vec::new(),
            generated: BTreeMap::new(),
            observe: None,
            fleet: None,
            run: None,
            budget: None,
            registry: None,
        }
    }
}

impl Config {
    pub fn path(project_root: &Path) -> PathBuf {
        project_root.join(".base/base.toml")
    }

    pub fn load(project_root: &Path) -> Result<Self> {
        Self::load_impl(project_root, true)
    }

    /// Load config and lockfile without checking `requires-base` against the running binary.
    /// Used by `base upgrade` and read-only zero-setup `base ingest` auditing.
    pub fn load_unchecked_version(project_root: &Path) -> Result<Self> {
        Self::load_impl(project_root, false)
    }

    pub fn load_for_audit(project_root: &Path) -> Result<Self> {
        Self::load_impl(project_root, false)
    }

    fn load_impl(project_root: &Path, enforce_requires_base: bool) -> Result<Self> {
        let path = Self::path(project_root);
        if let crate::integrity::RelativePathState::LinkOrReparse(at) =
            crate::integrity::probe_relative_path(project_root, ".base/base.toml")?
        {
            bail!(
                "refusing to follow symlink or reparse point {}",
                project_root.join(at).display()
            );
        }
        let source = crate::integrity::read_to_string_no_link(&path)
            .with_context(|| format!("cannot read {}; run `base init`", path.display()))?;
        let mut config: Self = toml::from_str(&source).map_err(|err| {
            let msg = err.to_string();
            if msg.contains("unknown field") {
                anyhow::anyhow!(
                    "invalid TOML in {}: {err} (this `.base/base.toml` may require a newer `base` release; check `requires-base` and upgrade `base`)",
                    path.display()
                )
            } else {
                anyhow::anyhow!("invalid TOML in {}: {err}", path.display())
            }
        })?;

        if config.version >= CONFIG_SCHEMA_V3 {
            if !config.generated.is_empty() {
                bail!(
                    "schema version 3 keeps generated hashes in `.base/base.lock`, not inline `[generated]` in `.base/base.toml`; run `base upgrade` or remove `[generated]` from `.base/base.toml`"
                );
            }
            if config.packs.iter().any(|p| !p.files.is_empty()) {
                bail!(
                    "schema version 3 keeps pack file hashes in `.base/base.lock`, not inline `[packs.files]` in `.base/base.toml`; run `base upgrade`"
                );
            }
            if let Some(lock) = Lockfile::load(project_root)? {
                config.hydrate_from_lockfile(lock)?;
            } else if !config.packs.is_empty() {
                bail!(
                    "schema version 3 declares adopted pack(s) in `.base/base.toml` but `.base/base.lock` is missing; restore `.base/base.lock` or re-adopt packs"
                );
            }
        }

        config.validate_impl(enforce_requires_base)?;
        Ok(config)
    }

    fn hydrate_from_lockfile(&mut self, lock: Lockfile) -> Result<()> {
        let declared_ids: BTreeSet<&str> = self.packs.iter().map(|p| p.id.as_str()).collect();
        for locked_id in lock.packs.keys() {
            if !declared_ids.contains(locked_id.as_str()) {
                bail!(
                    "`.base/base.lock` records pack `{locked_id}` which is not declared in `.base/base.toml`"
                );
            }
        }
        for pack in &mut self.packs {
            let Some(locked) = lock.packs.get(&pack.id) else {
                bail!(
                    "pack `{}` declared in `.base/base.toml` is missing from `.base/base.lock`",
                    pack.id
                );
            };
            if locked.version != pack.version {
                bail!(
                    "pack `{}` version mismatch between `.base/base.toml` ({}) and `.base/base.lock` ({})",
                    pack.id,
                    pack.version,
                    locked.version
                );
            }
            pack.files = locked.files.clone();
            pack.signature = locked.signature.clone();
            pack.signer_key_id = locked.signer_key_id.clone();
        }
        self.generated = lock.generated;
        Ok(())
    }

    pub fn build_lockfile(&self) -> Lockfile {
        let mut packs = BTreeMap::new();
        for pack in &self.packs {
            packs.insert(
                pack.id.clone(),
                LockedPack {
                    version: pack.version.clone(),
                    signer_key_id: pack.signer_key_id.clone(),
                    signature: pack.signature.clone(),
                    files: pack.files.clone(),
                },
            );
        }
        Lockfile {
            version: LOCKFILE_VERSION,
            packs,
            generated: self.generated.clone(),
        }
    }

    pub fn to_toml_intent_string(&self) -> Result<String> {
        if self.version >= CONFIG_SCHEMA_V3 {
            let view = ConfigIntentV3 {
                version: self.version,
                requires_base: &self.requires_base,
                targets: &self.targets,
                default_branch: &self.default_branch,
                gates: &self.gates,
                security: &self.security,
                trust: &self.trust,
                mcp: &self.mcp,
                scm: &self.scm,
                context: &self.context,
                packs: self
                    .packs
                    .iter()
                    .map(|p| PackIntentV3 {
                        id: &p.id,
                        version: &p.version,
                        description: &p.description,
                        source: &p.source,
                        git_ref: &p.git_ref,
                    })
                    .collect(),
                observe: &self.observe,
                fleet: &self.fleet,
                run: &self.run,
                budget: &self.budget,
                registry: &self.registry,
            };
            toml::to_string_pretty(&view).context("cannot serialize base v3 config")
        } else {
            toml::to_string_pretty(self).context("cannot serialize base v2 config")
        }
    }

    pub fn save(&self, project_root: &Path) -> Result<()> {
        let path = Self::path(project_root);
        let source = self.to_toml_intent_string()?;
        if self.version >= CONFIG_SCHEMA_V3 {
            // Write lockfile before config so packs/hashes exist on disk before base.toml references them.
            let lock = self.build_lockfile();
            lock.save(project_root)?;
        }
        atomic_write_text(&path, &source, "base config")
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_impl(true)
    }

    pub fn validate_without_runtime_check(&self) -> Result<()> {
        self.validate_impl(false)
    }

    fn validate_impl(&self, enforce_requires_base: bool) -> Result<()> {
        if self.version != CONFIG_SCHEMA_V2
            && self.version != CONFIG_SCHEMA_V3
            && self.version != CONFIG_SCHEMA_V4
        {
            bail!(
                "unsupported base config version {}; expected {}, {}, or {}",
                self.version,
                CONFIG_SCHEMA_V2,
                CONFIG_SCHEMA_V3,
                CONFIG_SCHEMA_V4
            );
        }
        if let Some(requirement) = &self.requires_base {
            let requirement = semver::VersionReq::parse(requirement)
                .context("requires-base must be a valid semantic-version requirement")?;
            if enforce_requires_base {
                let runtime = semver::Version::parse(env!("CARGO_PKG_VERSION"))
                    .expect("Cargo package version is valid semver");
                if !requirement.matches(&runtime) {
                    bail!(
                        "project requires Base `{requirement}`, but this runtime is {runtime}; install a compatible Base release or run `base upgrade`"
                    );
                }
            }
        }
        if self.targets.is_empty() {
            bail!("base config must enable at least one target");
        }
        let mut target_set = BTreeSet::new();
        for target in &self.targets {
            if !target_set.insert(target) {
                bail!("target `{target}` is listed more than once");
            }
        }
        validate_branch_name(&self.default_branch)?;
        let mut gate_ids = BTreeSet::new();
        let mut approval_paths = BTreeMap::<String, String>::new();
        for gate in &self.gates {
            validate_id(&gate.id, "gate")?;
            if !gate_ids.insert(gate.id.as_str()) {
                bail!("gate `{}` is declared more than once", gate.id);
            }
            if let Some(path) = &gate.satisfied_by {
                if gate.kind != GateKind::StageApproval {
                    bail!(
                        "gate `{}`: satisfied-by applies only to stage-approval gates",
                        gate.id
                    );
                }
                crate::integrity::validate_relative_path(
                    path,
                    &format!("gate `{}` satisfied-by", gate.id),
                )?;
                let normalized = path.to_ascii_lowercase();
                if let Some(existing) = approval_paths.insert(normalized, gate.id.clone()) {
                    bail!(
                        "gates `{existing}` and `{}` declare the same satisfied-by path `{path}`",
                        gate.id
                    );
                }
            }
            if let Some(suite) = &gate.require_verifier {
                if gate.kind != GateKind::StageApproval {
                    bail!(
                        "gate `{}`: require-verifier applies only to stage-approval gates",
                        gate.id
                    );
                }
                validate_id(suite, "verifier suite")?;
            }
        }
        let mut pack_ids = BTreeSet::new();
        for pack in &self.packs {
            validate_id(&pack.id, "pack")?;
            if !pack_ids.insert(pack.id.as_str()) {
                bail!("pack `{}` is listed more than once", pack.id);
            }
            semver::Version::parse(&pack.version)
                .with_context(|| format!("pack `{}` has invalid semantic version", pack.id))?;
            if pack.files.is_empty() {
                bail!("pack `{}` has no recorded files", pack.id);
            }
            for (path, hash) in &pack.files {
                crate::integrity::validate_relative_path(path, "pack file path")?;
                if !crate::integrity::is_sha256(hash) {
                    bail!("pack `{}` has invalid SHA-256 for `{path}`", pack.id);
                }
            }
            if let Some(source) = &pack.source {
                validate_pack_provenance(source, "pack source")?;
            }
            if let Some(git_ref) = &pack.git_ref {
                validate_pack_provenance(git_ref, "pack ref")?;
            }
        }
        self.security.validate()?;
        self.trust.validate()?;
        for (server, mcp) in &self.mcp {
            validate_id(server, "mcp server")?;
            mcp.validate(server)?;
        }
        if let Some(scm) = &self.scm {
            scm.validate()?;
        }
        self.context.validate()?;
        Ok(())
    }

    pub fn gate(&self, id: &str) -> Option<&Gate> {
        self.gates.iter().find(|gate| gate.id == id)
    }
}

fn atomic_write_text(path: &Path, source: &str, label: &str) -> Result<()> {
    let parent = path.parent().expect("target file has a parent directory");
    let mut temporary = tempfile::NamedTempFile::new_in(parent).with_context(|| {
        format!(
            "cannot create a temporary {label} under {}",
            parent.display()
        )
    })?;
    temporary
        .write_all(source.as_bytes())
        .with_context(|| format!("cannot write temporary {label}"))?;
    temporary
        .as_file()
        .sync_all()
        .with_context(|| format!("cannot sync temporary {label}"))?;
    temporary
        .persist(path)
        .map(|_| ())
        .map_err(|error| error.error)
        .with_context(|| format!("cannot atomically replace {}", path.display()))
}

pub(crate) fn validate_pack_provenance(value: &str, kind: &str) -> Result<()> {
    if value.trim().is_empty()
        || value != value.trim()
        || value.chars().any(char::is_control)
        || value.starts_with('-')
    {
        bail!(
            "{kind} `{value}` must be non-empty trimmed text without control chars or leading `-`"
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackRecord {
    pub id: String,
    pub version: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_key_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
}

#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Claude,
    Codex,
    Copilot,
    Cursor,
    Gemini,
    Antigravity,
    Dsh,
}

impl fmt::Display for Target {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Cursor => "cursor",
            Self::Gemini => "gemini",
            Self::Antigravity => "antigravity",
            Self::Dsh => "dsh",
        })
    }
}

impl FromStr for Target {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            "copilot" => Ok(Self::Copilot),
            "cursor" => Ok(Self::Cursor),
            "gemini" => Ok(Self::Gemini),
            "antigravity" => Ok(Self::Antigravity),
            "dsh" => Ok(Self::Dsh),
            _ => bail!("unknown target `{value}`"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub id: String,
    pub kind: GateKind,
    pub description: String,
    /// Run-folder-relative path of the artifact that satisfies this stage gate.
    #[serde(
        rename = "satisfied-by",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub satisfied_by: Option<String>,
    /// Verifier suite id that must have a passing run report before this gate can be approved.
    #[serde(
        rename = "require-verifier",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub require_verifier: Option<String>,
}

impl Gate {
    /// The response artifact path, relative to the run folder.
    pub fn approval_path(&self) -> String {
        self.satisfied_by
            .clone()
            .unwrap_or_else(|| format!("approvals/{}.md", self.id))
    }

    /// The pending-request marker derived from the response path.
    pub fn request_path(&self) -> String {
        format!("{}.request", self.approval_path())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum GateKind {
    StageApproval,
    StandingDenial,
}

impl fmt::Display for GateKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::StageApproval => "stage-approval",
            Self::StandingDenial => "standing-denial",
        })
    }
}

pub fn validate_id(id: &str, kind: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
    if !valid {
        bail!(
            "invalid {kind} id `{id}`; use lowercase letters, digits, and hyphens, starting with a letter"
        );
    }
    if !crate::integrity::portable_component(id) {
        bail!("invalid {kind} id `{id}`; the name is not portable across Windows and Unix");
    }
    Ok(())
}

pub(crate) fn validate_branch_name(branch: &str) -> Result<()> {
    let invalid = branch.is_empty()
        || branch != branch.trim()
        || branch == "@"
        || branch.starts_with('-')
        || branch.starts_with('/')
        || branch.ends_with('/')
        || branch.ends_with('.')
        || branch.contains("..")
        || branch.contains("@{")
        || branch.contains("//")
        || branch
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        || branch.contains([
            '~', '^', ':', '?', '*', '[', '\\', ';', '&', '|', '$', '`', '\'', '"', '<', '>', '(',
            ')', '!', '%', '{', '}', ',',
        ])
        || branch.split('/').any(|component| {
            component.is_empty() || component.starts_with('.') || component.ends_with(".lock")
        });
    if invalid {
        bail!(
            "invalid default_branch `{branch}`; use a valid Git branch name without whitespace, control characters, ref metacharacters, or traversal components"
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMode {
    ReadOnly,
    #[default]
    WorkspaceWrite,
}

impl SandboxMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::WorkspaceWrite => "workspace-write",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxNetwork {
    Off,
    #[default]
    Restricted,
    Allow,
}

impl SandboxNetwork {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Restricted => "restricted",
            Self::Allow => "allow",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct SandboxPolicy {
    #[serde(default)]
    pub mode: SandboxMode,
    #[serde(default)]
    pub network: SandboxNetwork,
    #[serde(
        rename = "allow-domains",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub allow_domains: Vec<String>,
}

impl SandboxPolicy {
    pub fn validate(&self) -> Result<()> {
        for domain in &self.allow_domains {
            let trimmed = domain.trim();
            if trimmed.is_empty()
                || trimmed != domain
                || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
                || trimmed.contains('/')
                || trimmed.contains("://")
            {
                bail!(
                    "security.sandbox.allow-domains entry `{domain}` must be a clean hostname or wildcard domain without scheme or path"
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct SecurityPolicy {
    #[serde(
        rename = "protected-paths",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub protected_paths: Vec<String>,
    #[serde(
        rename = "deny-read-paths",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub deny_read_paths: Vec<String>,
    #[serde(
        rename = "deny-commands",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub deny_commands: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mcp: BTreeMap<String, McpServerPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<SandboxPolicy>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum McpAccessMode {
    #[default]
    Unrestricted,
    ReadOnly,
    Allowlist,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct McpServerPolicy {
    #[serde(default)]
    pub mode: McpAccessMode,
    #[serde(rename = "allow-tools", default, skip_serializing_if = "Vec::is_empty")]
    pub allow_tools: Vec<String>,
    #[serde(rename = "deny-tools", default, skip_serializing_if = "Vec::is_empty")]
    pub deny_tools: Vec<String>,
}

impl SecurityPolicy {
    pub fn is_empty(&self) -> bool {
        self.protected_paths.is_empty()
            && self.deny_read_paths.is_empty()
            && self.deny_commands.is_empty()
            && self.mcp.is_empty()
            && self.sandbox.is_none()
    }

    pub fn has_file_write_guards(&self) -> bool {
        !self.protected_paths.is_empty() || !self.deny_read_paths.is_empty()
    }

    pub fn has_file_read_guards(&self) -> bool {
        !self.deny_read_paths.is_empty()
    }

    pub fn has_shell_guards(&self) -> bool {
        !self.protected_paths.is_empty()
            || !self.deny_read_paths.is_empty()
            || !self.deny_commands.is_empty()
    }

    pub fn has_mcp_guards(&self) -> bool {
        !self.mcp.is_empty() || self.has_file_write_guards()
    }

    pub fn validate(&self) -> Result<()> {
        for path in &self.protected_paths {
            validate_path_glob(path, "security.protected-paths")?;
        }
        for path in &self.deny_read_paths {
            validate_path_glob(path, "security.deny-read-paths")?;
        }
        for argv in &self.deny_commands {
            validate_deny_command(argv)?;
        }
        for (server, policy) in &self.mcp {
            validate_id(server, "mcp server")?;
            for glob in &policy.allow_tools {
                validate_tool_glob(glob, &format!("security.mcp.{server}.allow-tools"))?;
            }
            for glob in &policy.deny_tools {
                validate_tool_glob(glob, &format!("security.mcp.{server}.deny-tools"))?;
            }
        }
        if let Some(sandbox) = &self.sandbox {
            sandbox.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TrustTier {
    SelfAsserted,
    LocalSigned,
    CiIssued,
}

impl TrustTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SelfAsserted => "self-asserted",
            Self::LocalSigned => "local-signed",
            Self::CiIssued => "ci-issued",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct TrustPolicy {
    #[serde(
        rename = "trusted-keys",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub trusted_keys: Vec<String>,
    #[serde(
        rename = "require-tier",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub require_tier: Option<TrustTier>,
    #[serde(rename = "require-approval", default, skip_serializing_if = "is_false")]
    pub require_approval: bool,
    #[serde(
        rename = "require-verifier-signature",
        default,
        skip_serializing_if = "is_false"
    )]
    pub require_verifier_signature: bool,
    #[serde(
        rename = "require-signed-packs",
        default,
        skip_serializing_if = "is_false"
    )]
    pub require_signed_packs: bool,
    #[serde(
        rename = "allowed-pack-signers",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub allowed_pack_signers: Vec<String>,
}

impl TrustPolicy {
    pub fn is_empty(&self) -> bool {
        self.trusted_keys.is_empty()
            && self.require_tier.is_none()
            && !self.require_approval
            && !self.require_verifier_signature
            && !self.require_signed_packs
            && self.allowed_pack_signers.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        for key in &self.trusted_keys {
            validate_public_key_ref(key, "trust.trusted-keys")?;
        }
        for signer in &self.allowed_pack_signers {
            validate_public_key_ref(signer, "trust.allowed-pack-signers")?;
        }
        Ok(())
    }
}

fn validate_public_key_ref(value: &str, kind: &str) -> Result<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed != value || trimmed.chars().any(char::is_control) {
        bail!("{kind} entry `{value}` must be non-empty without control characters");
    }
    if trimmed.starts_with(crate::attest::SECRET_KEY_PREFIX) {
        bail!("{kind} must never contain an Ed25519 secret key; use a public key or `.pub` path");
    }
    if trimmed.starts_with(crate::attest::PUBLIC_KEY_PREFIX) || trimmed.starts_with("sha256:") {
        return Ok(());
    }
    crate::integrity::validate_relative_path(trimmed, kind)?;
    Ok(())
}

/// Declarative, secret-free MCP server contract in `.base/base.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct McpServerConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Environment variable NAMES passed through to the MCP server (never literal secret values).
    #[serde(rename = "env-vars", default, skip_serializing_if = "Vec::is_empty")]
    pub env_vars: Vec<String>,
    /// HTTP headers bound to environment variable names in `Header-Name=ENV_VAR` form.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<String>,
}

impl McpServerConfig {
    pub fn validate(&self, server: &str) -> Result<()> {
        match (&self.command, &self.url) {
            (Some(_), Some(_)) => {
                bail!("mcp.{server} cannot declare both `command` and `url`");
            }
            (None, None) => {
                bail!("mcp.{server} must declare either `command` (stdio) or `url` (http/sse)");
            }
            (Some(cmd), None) => {
                if cmd.trim().is_empty()
                    || cmd != cmd.trim()
                    || cmd.chars().any(|c| c.is_control() || c.is_whitespace())
                {
                    bail!(
                        "mcp.{server}.command `{cmd}` must be a single executable without whitespace or control characters"
                    );
                }
                for arg in &self.args {
                    if arg.chars().any(char::is_control) {
                        bail!("mcp.{server}.args cannot contain control characters");
                    }
                }
                if !self.headers.is_empty() {
                    bail!("mcp.{server}.headers applies only to `url` servers");
                }
            }
            (None, Some(url)) => {
                if !(url.starts_with("https://") || url.starts_with("http://localhost"))
                    || url.chars().any(|c| c.is_control() || c.is_whitespace())
                {
                    bail!(
                        "mcp.{server}.url `{url}` must be an `https://` (or `http://localhost`) URL without whitespace"
                    );
                }
                if !self.args.is_empty() {
                    bail!("mcp.{server}.args applies only to `command` servers");
                }
                for hdr in &self.headers {
                    let Some((name, env_var)) = hdr.split_once('=') else {
                        bail!(
                            "mcp.{server}.headers entry `{hdr}` must use `Header-Name=ENV_VAR` format (never embed literal secrets)"
                        );
                    };
                    if name.trim().is_empty()
                        || name != name.trim()
                        || name.chars().any(|c| c.is_control() || c.is_whitespace())
                    {
                        bail!("mcp.{server}.headers has invalid header name `{name}`");
                    }
                    validate_env_var_name(env_var, &format!("mcp.{server}.headers"))?;
                }
            }
        }
        for env_var in &self.env_vars {
            validate_env_var_name(env_var, &format!("mcp.{server}.env-vars"))?;
        }
        Ok(())
    }
}

fn validate_env_var_name(name: &str, kind: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && name
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_uppercase() || *b == b'_');
    if !valid {
        bail!(
            "{kind} entry `{name}` must be an environment variable name (`^[A-Z_][A-Z0-9_]*$`), never a literal value or secret"
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ScmProvider {
    #[default]
    Github,
}

impl ScmProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ScmPolicy {
    #[serde(default)]
    pub provider: ScmProvider,
    #[serde(rename = "require-branch-protection", default = "default_true")]
    pub require_branch_protection: bool,
    #[serde(rename = "min-approving-reviews", default = "default_one")]
    pub min_approving_reviews: u64,
    #[serde(rename = "dismiss-stale-reviews", default = "default_true")]
    pub dismiss_stale_reviews: bool,
    #[serde(rename = "require-code-owners", default)]
    pub require_code_owners: bool,
    #[serde(rename = "disallow-bypass", default = "default_true")]
    pub disallow_bypass: bool,
    #[serde(
        rename = "required-checks",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub required_checks: Vec<String>,
}

impl Default for ScmPolicy {
    fn default() -> Self {
        Self {
            provider: ScmProvider::Github,
            require_branch_protection: true,
            min_approving_reviews: 1,
            dismiss_stale_reviews: true,
            require_code_owners: false,
            disallow_bypass: true,
            required_checks: Vec::new(),
        }
    }
}

impl ScmPolicy {
    pub fn validate(&self) -> Result<()> {
        for check in &self.required_checks {
            if check.trim().is_empty()
                || check != check.trim()
                || check.chars().any(char::is_control)
            {
                bail!(
                    "scm.required-checks entry `{check}` must be non-empty trimmed text without control characters"
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct ContextBudget {
    #[serde(
        rename = "max-always-on-tokens",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub max_always_on_tokens: Option<usize>,
}

impl ContextBudget {
    pub const DEFAULT_MAX_ALWAYS_ON_TOKENS: usize = 6_000;

    pub fn is_empty(&self) -> bool {
        self.max_always_on_tokens.is_none()
    }

    pub fn effective_max_tokens(&self) -> usize {
        self.max_always_on_tokens
            .unwrap_or(Self::DEFAULT_MAX_ALWAYS_ON_TOKENS)
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(limit) = self.max_always_on_tokens
            && limit < 256
        {
            bail!("context.max-always-on-tokens must be at least 256 (got {limit})");
        }
        Ok(())
    }
}

pub(crate) fn validate_deny_command(argv: &[String]) -> Result<()> {
    if argv.is_empty() {
        bail!("security.deny-commands entries must contain at least one argument");
    }
    for token in argv {
        if token.is_empty()
            || token.chars().any(char::is_control)
            || token.chars().any(char::is_whitespace)
        {
            bail!(
                "security.deny-commands token `{token}` must be non-empty without whitespace or control characters"
            );
        }
    }
    Ok(())
}

pub(crate) fn validate_path_glob(glob: &str, kind: &str) -> Result<()> {
    if glob.trim().is_empty()
        || glob != glob.trim()
        || glob == "."
        || glob.chars().any(char::is_control)
        || glob.starts_with('/')
        || glob.contains('\\')
        || glob.contains(':')
        || glob.contains(['(', ')'])
        || glob.split('/').any(|segment| segment == "..")
    {
        bail!(
            "{kind} glob `{glob}` must be a clean repo-relative POSIX glob without `.`, `..`, backslashes, parentheses, drive letters, or leading slashes"
        );
    }
    Ok(())
}

fn validate_tool_glob(glob: &str, kind: &str) -> Result<()> {
    if glob.is_empty()
        || !glob
            .chars()
            .all(|ch| ch.is_ascii_graphic() && !ch.is_ascii_whitespace())
    {
        bail!("{kind} glob `{glob}` must be non-empty printable ASCII without whitespace");
    }
    Ok(())
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn default_true() -> bool {
    true
}

fn default_one() -> u64 {
    1
}

fn default_lockfile_version() -> u32 {
    LOCKFILE_VERSION
}

fn default_version() -> u32 {
    CONFIG_SCHEMA_V3
}

pub fn default_base_requirement() -> String {
    ">=3.0.0, <4.0.0".to_owned()
}

fn default_targets() -> Vec<Target> {
    vec![
        Target::Claude,
        Target::Codex,
        Target::Copilot,
        Target::Cursor,
        Target::Gemini,
        Target::Antigravity,
    ]
}

fn default_branch() -> String {
    "main".to_owned()
}

fn default_gates() -> Vec<Gate> {
    vec![
        Gate {
            id: "plan-approval".to_owned(),
            kind: GateKind::StageApproval,
            description: "Do not execute until the user explicitly approves the written plan."
                .to_owned(),
            satisfied_by: Some("approvals/plan-approval.md".to_owned()),
            require_verifier: None,
        },
        Gate {
            id: "never-push-default-branch".to_owned(),
            kind: GateKind::StandingDenial,
            description: "Never push directly to the repository default branch.".to_owned(),
            satisfied_by: None,
            require_verifier: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips_as_v3_intent_and_lockfile() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".base")).unwrap();
        let mut cfg = Config::default();
        cfg.generated.insert("CLAUDE.md".to_owned(), "a".repeat(64));
        cfg.save(dir.path()).unwrap();

        let toml_text = std::fs::read_to_string(dir.path().join(".base/base.toml")).unwrap();
        assert!(toml_text.contains("version = 3"));
        assert!(!toml_text.contains("[generated]"));
        let lock_text = std::fs::read_to_string(dir.path().join(".base/base.lock")).unwrap();
        assert!(lock_text.contains("CLAUDE.md"));

        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded, cfg);
    }

    #[test]
    fn v1_runtime_contract_is_rejected_before_mutation() {
        let config = Config {
            version: 1,
            ..Config::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn identifiers_are_conservative() {
        assert!(validate_id("plan-approval", "gate").is_ok());
        assert!(validate_id("Plan", "gate").is_err());
        assert!(validate_id("2plan", "gate").is_err());
        assert!(validate_id("con", "gate").is_err());
    }

    #[test]
    fn default_branch_is_safe_for_native_renderers() {
        for valid in ["main", "release/2026-07", "feature_base"] {
            let config = Config {
                default_branch: valid.to_owned(),
                ..Config::default()
            };
            assert!(config.validate().is_ok(), "{valid}");
        }
        for invalid in [
            "",
            " main",
            "main ",
            "-main",
            ".main",
            "a..b",
            "a@{b",
            "a b",
            "a~b",
            "a:b",
            "a\\b",
            "a{b",
            "a}b",
            "a,b",
            "a;b",
            "a&b",
            "a|b",
            "topic.lock",
            "topic/.hidden",
        ] {
            let config = Config {
                default_branch: invalid.to_owned(),
                ..Config::default()
            };
            assert!(config.validate().is_err(), "{invalid}");
        }
    }

    #[test]
    fn satisfied_by_is_constrained_to_stage_gates_and_safe_paths() {
        let mut config = Config::default();
        config.gates[1].satisfied_by = Some("approvals/deny.md".to_owned());
        assert!(config.validate().is_err(), "standing denial cannot declare");
        let mut config = Config::default();
        config.gates[0].satisfied_by = Some("../outside.md".to_owned());
        assert!(config.validate().is_err(), "path escapes the run folder");
        let mut config = Config::default();
        config.gates[0].satisfied_by = Some("/absolute.md".to_owned());
        assert!(config.validate().is_err(), "absolute path rejected");
        let mut config = Config::default();
        config.gates[0].satisfied_by = Some("approvals\\decision.md".to_owned());
        assert!(
            config.validate().is_err(),
            "non-portable separator rejected"
        );
        assert!(Config::default().validate().is_ok());
    }

    #[test]
    fn stage_gates_cannot_share_an_approval_artifact() {
        let mut config = Config::default();
        config.gates.push(Gate {
            id: "security-review".to_owned(),
            kind: GateKind::StageApproval,
            description: "Review security".to_owned(),
            satisfied_by: Some("APPROVALS/PLAN-APPROVAL.MD".to_owned()),
            require_verifier: None,
        });
        assert!(config.validate().is_err());
    }

    #[test]
    fn require_verifier_is_constrained_to_stage_gates_and_valid_ids() {
        let mut config = Config::default();
        config.gates[1].require_verifier = Some("base".to_owned());
        assert!(config.validate().is_err());

        let mut config = Config::default();
        config.gates[0].require_verifier = Some("../bad".to_owned());
        assert!(config.validate().is_err());

        let mut config = Config::default();
        config.gates[0].require_verifier = Some("base".to_owned());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn approval_paths_derive_mechanically() {
        let gate = Config::default().gate("plan-approval").unwrap().clone();
        assert_eq!(gate.approval_path(), "approvals/plan-approval.md");
        assert_eq!(gate.request_path(), "approvals/plan-approval.md.request");
        let bare = Gate {
            satisfied_by: None,
            ..gate
        };
        assert_eq!(bare.approval_path(), "approvals/plan-approval.md");
    }

    #[test]
    fn security_mcp_trust_and_scm_validate_strictly() {
        let config = Config {
            security: SecurityPolicy {
                protected_paths: vec![
                    "infra/prod/**".to_owned(),
                    ".github/workflows/**".to_owned(),
                ],
                deny_read_paths: vec![".env".to_owned(), "**/*.pem".to_owned()],
                deny_commands: vec![
                    vec!["git".to_owned(), "push".to_owned(), "--force".to_owned()],
                    vec!["terraform".to_owned(), "apply".to_owned()],
                ],
                mcp: BTreeMap::from([(
                    "github".to_owned(),
                    McpServerPolicy {
                        mode: McpAccessMode::ReadOnly,
                        allow_tools: vec!["search_*".to_owned()],
                        deny_tools: vec!["delete_repository".to_owned()],
                    },
                )]),
                sandbox: Some(SandboxPolicy {
                    mode: SandboxMode::WorkspaceWrite,
                    network: SandboxNetwork::Restricted,
                    allow_domains: vec!["api.github.com".to_owned()],
                }),
            },
            trust: TrustPolicy {
                trusted_keys: vec!["keys/ci.pub".to_owned()],
                require_tier: Some(TrustTier::CiIssued),
                require_approval: true,
                require_verifier_signature: true,
                require_signed_packs: true,
                allowed_pack_signers: vec!["keys/pack.pub".to_owned()],
            },
            mcp: BTreeMap::from([(
                "github".to_owned(),
                McpServerConfig {
                    command: Some("npx".to_owned()),
                    args: vec![
                        "-y".to_owned(),
                        "@modelcontextprotocol/server-github".to_owned(),
                    ],
                    url: None,
                    env_vars: vec!["GITHUB_PERSONAL_ACCESS_TOKEN".to_owned()],
                    headers: Vec::new(),
                },
            )]),
            scm: Some(ScmPolicy {
                required_checks: vec!["CI".to_owned()],
                ..ScmPolicy::default()
            }),
            context: ContextBudget {
                max_always_on_tokens: Some(4_000),
            },
            ..Config::default()
        };
        assert!(config.validate().is_ok());
        let encoded = config.to_toml_intent_string().unwrap();
        let decoded: Config = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, config);

        // Secret keys rejected in trust.trusted-keys
        let mut bad_trust = config.clone();
        bad_trust.trust.trusted_keys = vec!["base-ed25519-secret-v1:AAAA".to_owned()];
        assert!(bad_trust.validate().is_err());

        // Literal secret rejected in mcp.env-vars
        let mut bad_env = config.clone();
        bad_env
            .mcp
            .get_mut("github")
            .unwrap()
            .env_vars
            .push("ghp_12345secret".to_owned());
        assert!(bad_env.validate().is_err());

        // Insecure http remote MCP URL rejected
        let mut bad_url = config;
        bad_url.mcp.insert(
            "docs".to_owned(),
            McpServerConfig {
                command: None,
                args: Vec::new(),
                url: Some("http://evil.example.com/sse".to_owned()),
                env_vars: Vec::new(),
                headers: Vec::new(),
            },
        );
        assert!(bad_url.validate().is_err());
    }

    #[test]
    fn v4_tables_parse_with_strict_keys() {
        let source = r#"
version = 4
targets = ["claude"]
default_branch = "main"

[observe]
enabled = false
retention-days = 30
redact-paths = [".env"]

[observe.pricing]
"claude-opus" = { input-per-mtok = 15.0, output-per-mtok = 75.0 }

[fleet]
orgs = ["acme"]
cache-ttl-minutes = 60
read-only = true

[run]
default-runner = "dsh"

[run.runners.dsh]
command = "dsh"
args = ["run"]

[run.risk-tiers]
low = ["docs/**"]
high = [".github/**"]

[budget]
max-usd = 25.0
max-tokens = 2000000
max-wall-minutes = 120

[registry]
index = "https://example.com/index.git"
"#;
        let config: Config = toml::from_str(source).expect("v4 parses");
        assert_eq!(config.version, CONFIG_SCHEMA_V4);
        let observe = config.observe.clone().unwrap();
        assert_eq!(observe.enabled, Some(false));
        assert_eq!(observe.retention_days, Some(30));
        assert_eq!(observe.pricing["claude-opus"].input_per_mtok, 15.0);
        assert_eq!(
            config.run.as_ref().unwrap().default_runner.as_deref(),
            Some("dsh")
        );
        assert_eq!(config.budget.as_ref().unwrap().max_usd, Some(25.0));
        assert!(config.registry.is_some());

        let bad =
            "version = 4\ntargets = [\"claude\"]\ndefault_branch = \"main\"\n[run]\nunknown = 1\n";
        assert!(toml::from_str::<Config>(bad).is_err());
    }
}
