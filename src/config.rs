use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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
    /// Declarative runtime security guardrails enforced by `base __hook pre-tool`.
    #[serde(default, skip_serializing_if = "SecurityPolicy::is_empty")]
    pub security: SecurityPolicy,
    /// Ordered, repository-vendored composition layers. Later packs win by canonical ID.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packs: Vec<PackRecord>,
    #[serde(default)]
    pub generated: BTreeMap<String, String>,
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
            packs: Vec::new(),
            generated: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn path(project_root: &Path) -> PathBuf {
        project_root.join(".base/base.toml")
    }

    pub fn load(project_root: &Path) -> Result<Self> {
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
        let config: Self = toml::from_str(&source).map_err(|err| {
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
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self, project_root: &Path) -> Result<()> {
        let path = Self::path(project_root);
        let source = toml::to_string_pretty(self).context("cannot serialize base config")?;
        let parent = path.parent().expect("base config has a parent directory");
        let mut temporary = tempfile::NamedTempFile::new_in(parent).with_context(|| {
            format!(
                "cannot create a temporary config under {}",
                parent.display()
            )
        })?;
        temporary
            .write_all(source.as_bytes())
            .context("cannot write temporary base config")?;
        temporary
            .as_file()
            .sync_all()
            .context("cannot sync temporary base config")?;
        temporary
            .persist(&path)
            .map(|_| ())
            .map_err(|error| error.error)
            .with_context(|| format!("cannot atomically replace {}", path.display()))
    }

    pub fn validate(&self) -> Result<()> {
        if self.version != 2 {
            bail!(
                "unsupported base config version {}; expected 2",
                self.version
            );
        }
        if let Some(requirement) = &self.requires_base {
            let requirement = semver::VersionReq::parse(requirement)
                .context("requires-base must be a valid semantic-version requirement")?;
            let runtime = semver::Version::parse(env!("CARGO_PKG_VERSION"))
                .expect("Cargo package version is valid semver");
            if !requirement.matches(&runtime) {
                bail!(
                    "project requires Base `{requirement}`, but this runtime is {runtime}; install a compatible Base release"
                );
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
        Ok(())
    }

    pub fn gate(&self, id: &str) -> Option<&Gate> {
        self.gates.iter().find(|gate| gate.id == id)
    }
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

fn default_version() -> u32 {
    2
}

fn default_base_requirement() -> String {
    ">=1.0.0, <2.0.0".to_owned()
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
    fn default_config_round_trips() {
        let source = toml::to_string_pretty(&Config::default()).unwrap();
        let parsed: Config = toml::from_str(&source).unwrap();
        assert_eq!(parsed, Config::default());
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
    fn security_policy_round_trips_and_validates() {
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
            },
            ..Config::default()
        };
        assert!(config.validate().is_ok());
        let encoded = toml::to_string_pretty(&config).unwrap();
        let decoded: Config = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, config);

        for bad_path in [
            "../secret",
            "/etc/passwd",
            "C:/secret",
            " ",
            ".env\0",
            ".",
            "infra\\prod",
            "src/(a)",
        ] {
            let mut bad = config.clone();
            bad.security.deny_read_paths = vec![bad_path.to_owned()];
            assert!(bad.validate().is_err(), "{bad_path:?}");
        }

        let mut ws_cmd = config.clone();
        ws_cmd.security.deny_commands = vec![vec!["rm -rf /".to_owned()]];
        assert!(ws_cmd.validate().is_err());

        let mut empty_cmd = config.clone();
        empty_cmd.security.deny_commands = vec![vec![]];
        assert!(empty_cmd.validate().is_err());

        let mut bad_mcp = config.clone();
        bad_mcp
            .security
            .mcp
            .insert("Bad_Server".to_owned(), McpServerPolicy::default());
        assert!(bad_mcp.validate().is_err());

        let mut bad_glob = config;
        bad_glob.security.mcp.insert(
            "github".to_owned(),
            McpServerPolicy {
                mode: McpAccessMode::Allowlist,
                allow_tools: vec!["bad space".to_owned()],
                deny_tools: Vec::new(),
            },
        );
        assert!(bad_glob.validate().is_err());
    }
}
