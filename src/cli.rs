use std::fmt;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum WorkStatus {
    Todo,
    Doing,
    Review,
    Done,
}

impl WorkStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Doing => "doing",
            Self::Review => "review",
            Self::Done => "done",
        }
    }
}

impl fmt::Display for WorkStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum WorkVerdict {
    #[default]
    #[value(skip)]
    Pending,
    Pass,
    Fail,
}

impl WorkVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Pass => "pass",
            Self::Fail => "fail",
        }
    }
}

impl fmt::Display for WorkVerdict {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Parser)]
#[command(name = "base", version, about)]
pub struct Cli {
    /// Emit machine-readable JSON.
    #[arg(long, global = true)]
    pub json: bool,

    /// Start discovery from this directory.
    #[arg(long, global = true, value_name = "PATH")]
    pub directory: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Scaffold a global canon or project overlay.
    Init(InitArgs),
    /// Onboard a repository: scaffold, adopt a pack, validate, and sync.
    Start(StartArgs),
    /// Upgrade a legacy schema v2 repository to schema v3 (`.base/base.toml` + `.base/base.lock`).
    Upgrade(UpgradeArgs),
    /// Compile canon into active harness surfaces.
    Sync(SyncArgs),
    /// Validate canon and report gate enforcement fidelity.
    Check(CheckArgs),
    /// Commit secret-free telemetry into the append-only observe store.
    Observe(ObserveArgs),
    /// Read organization-wide repository posture.
    Fleet(FleetArgs),
    /// Vendor or verify the signed pack registry index.
    Registry(RegistryArgs),
    /// Supervise a declared runner against a work item.
    Run(RunArgs),
    /// Copy a global-library pack into the project canon.
    Adopt(AdoptArgs),
    /// Inverse-read another system's harness surfaces into a portable inventory.
    Ingest(IngestArgs),
    /// Scaffold or validate a canon pack.
    Pack(PackArgs),
    /// Scaffold a canon definition or list composed definitions.
    Canon(CanonArgs),
    /// Manage project work items.
    Work(WorkArgs),
    /// Inspect run history or one run folder.
    Log(LogArgs),
    /// Record a stage-gate approval or denial as a run artifact.
    Approve(ApproveArgs),
    /// Execute a canonical verifier suite and optionally retain its evidence.
    Verify(VerifyArgs),
    /// Manage portable cross-session project state.
    State(StateArgs),
    /// Diagnose Base installation, project health, sync status, and hook readiness.
    Doctor(DoctorArgs),
    /// Generate shell completion scripts for base.
    Completions(CompletionsArgs),
    /// Generate an Ed25519 attestation signing keypair.
    Keygen(KeygenArgs),
    /// Create, verify, or reconcile zero-config signed agent-change receipts.
    Attest(Box<AttestArgs>),
    /// Export or drift-check authoritative Forge/SCM branch protection rulesets against `.base/base.toml`.
    Scm(ScmArgs),
    /// Internal harness-hook entrypoint.
    #[command(name = "__hook", hide = true)]
    Hook(HookArgs),
}

#[derive(Debug, Args)]
pub struct AdoptArgs {
    /// Pack ID (folder name under BASE_HOME/canon/packs/ or in the remote source).
    #[arg(required_unless_present = "check_updates")]
    pub pack: Option<String>,

    /// Replace an adopted pack with a strictly newer, immutable library version.
    #[arg(long)]
    pub upgrade: bool,

    /// With `--upgrade`: allow replacing an adopted pack whose bytes changed at the same version
    /// (the v1 -> v2 manifest migration). Review the diff before committing.
    #[arg(long)]
    pub force: bool,

    /// Adopt directly from a local directory or Git repository URL instead of BASE_HOME.
    #[arg(long, value_name = "SOURCE")]
    pub from: Option<String>,

    /// Git tag, branch, or commit to fetch when updating or adopting from a Git repository.
    #[arg(long = "ref", value_name = "REF")]
    pub git_ref: Option<String>,

    /// Check whether installed pack(s) have newer versions in their upstream/library source without modifying disk.
    #[arg(long = "check-updates", conflicts_with = "upgrade")]
    pub check_updates: bool,

    /// Require a valid Ed25519 DSSE pack signature (`pack.dsse.json`) against `[trust]` or `--public-key`.
    #[arg(long = "require-signed")]
    pub require_signed: bool,

    /// Trusted Ed25519 public key file path or inline string for verifying `pack.dsse.json`.
    #[arg(long = "public-key", value_name = "PATH_OR_KEY")]
    pub public_keys: Vec<String>,
}

#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// Target shell (`bash`, `elvish`, `fish`, `powershell`, `zsh`).
    #[arg(value_enum)]
    pub shell: clap_complete::Shell,
}

#[derive(Debug, Args)]
pub struct IngestArgs {
    /// Path to the source repository or harness directory (Claude Code, Codex, Copilot, Cursor, Gemini CLI, or Antigravity).
    pub path: PathBuf,

    /// Record the inventory and mapping report under this existing run folder.
    #[arg(long, value_name = "RUN")]
    pub run: Option<String>,

    /// Write a standalone executive scorecard (.html or .md) to this path.
    #[arg(long, value_name = "PATH")]
    pub report: Option<PathBuf>,

    /// Lift portable custom agents, skills, and rules into canonical definitions under this directory.
    #[arg(long, value_name = "DIR", conflicts_with = "fleet")]
    pub scaffold: Option<PathBuf>,

    /// Compare the fleet scorecard against a prior JSON snapshot produced by `base ingest --fleet --json`.
    #[arg(long, value_name = "SNAPSHOT", requires = "fleet")]
    pub baseline: Option<PathBuf>,

    /// Exit non-zero if comparing against `--baseline` reveals any repository or fleet score regression.
    #[arg(long, requires = "baseline")]
    pub fail_on_regression: bool,

    /// Fail with a non-zero exit code if the governance scorecard overall score is below this threshold (0..=100).
    #[arg(long, value_name = "SCORE", value_parser = clap::value_parser!(u8).range(0..=100))]
    pub min_score: Option<u8>,

    /// Scan a directory of repositories and aggregate an org-wide Fleet Governance Scorecard.
    #[arg(long)]
    pub fleet: bool,

    /// Emit prioritized per-repository GitOps remediation commands for a `--fleet` audit.
    #[arg(long, requires = "fleet")]
    pub remediate: bool,
}

#[derive(Debug, Args)]
pub struct PackArgs {
    #[command(subcommand)]
    pub command: PackCommand,
}

#[derive(Debug, Args)]
pub struct CanonArgs {
    #[command(subcommand)]
    pub command: CanonCommand,
}

#[derive(Debug, Subcommand)]
pub enum CanonCommand {
    /// Scaffold a canon definition with valid frontmatter.
    New {
        /// Canon kind to scaffold.
        #[arg(value_enum)]
        kind: CanonKind,

        /// Canonical id (lowercase letters, digits, hyphens).
        id: String,

        /// Draft into this global-library pack instead of the project overlay.
        #[arg(long, value_name = "PACK")]
        pack: Option<String>,
    },
    /// List composed canon definitions and their source tier.
    List {
        /// Restrict the listing to one canon kind.
        #[arg(value_enum)]
        kind: Option<CanonKind>,
    },
    /// Export composed canon as a deterministic JSON projection for runtime adapters.
    Export {
        /// Output format. Only `json` is available in v3.
        #[arg(long, value_name = "FORMAT", default_value = "json")]
        format: String,

        /// Restrict the target map to one active target.
        #[arg(long, value_name = "TARGET")]
        target: Option<String>,

        /// Include `$BASE_HOME` global definitions (excluded by default).
        #[arg(long)]
        include_global: bool,

        /// Add a non-deterministic `generated_at` stamp.
        #[arg(long)]
        stamp: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum CanonKind {
    Rule,
    Agent,
    Skill,
    Stage,
    Pipeline,
    Policy,
    Verifier,
    Knowledge,
}

#[derive(Debug, Subcommand)]
pub enum PackCommand {
    /// Scaffold an empty library pack skeleton under BASE_HOME/canon/packs/.
    New {
        /// Pack ID (folder name under BASE_HOME/canon/packs/).
        id: String,
    },
    /// Validate a drafted pack's manifest, capabilities, paths, canonical frontmatter, and optional DSSE signature.
    Check {
        /// Path to the pack root (the directory containing pack.md).
        path: PathBuf,
        /// Trusted Ed25519 public key file path or inline string for verifying `pack.dsse.json`.
        #[arg(long = "public-key", value_name = "PATH_OR_KEY")]
        public_keys: Vec<String>,
        /// Fail unless `pack.dsse.json` exists and verifies against a trusted public key.
        #[arg(long = "require-signed")]
        require_signed: bool,
    },
    /// Sign a pack directory with an Ed25519 keypair, writing `pack.dsse.json`.
    Sign {
        /// Path to the pack root (the directory containing pack.md).
        path: PathBuf,
        /// Path to an Ed25519 secret key file (or set `BASE_ATTEST_KEY`).
        #[arg(long = "key-file", value_name = "PATH")]
        key_file: Option<PathBuf>,
    },
    /// Write or refresh the canonical `checksum:` line in `pack.md`.
    Seal {
        /// Path to the pack root (the directory containing pack.md).
        path: PathBuf,

        /// Upgrade a legacy manifest to `base.pack/v2` before sealing.
        #[arg(long)]
        to_v2: bool,
    },
}

#[derive(Debug, Args)]
pub struct ApproveArgs {
    /// Run slug (folder name under .base/runs/).
    pub run: String,

    /// Stage-approval gate ID.
    pub gate: String,

    /// Record a denial instead of an approval.
    #[arg(long)]
    pub deny: bool,

    /// Who is deciding. Defaults to git user.name, then the OS username.
    #[arg(long, value_name = "WHO")]
    pub by: Option<String>,

    /// Context for the record, e.g. the standing directive being cited.
    #[arg(long, value_name = "TEXT")]
    pub note: Option<String>,

    /// Require a passing run report for this verifier suite under the run before approving.
    #[arg(long = "require-verifier", value_name = "SUITE")]
    pub require_verifier: Option<String>,

    /// Sign the approval with RFC 2104 HMAC-SHA256 using `--key-file` or `BASE_SIGNING_KEY`.
    #[arg(long)]
    pub sign: bool,

    /// Path to a regular file containing the HMAC signing key (defaults to BASE_SIGNING_KEY env var).
    #[arg(long = "key-file", value_name = "PATH", requires = "sign")]
    pub key_file: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Verifier suite ID from canonical verifiers.
    pub suite: String,

    /// Record the report under this existing run folder.
    #[arg(long, value_name = "RUN")]
    pub run: Option<String>,

    /// Sign the retained evidence receipt with RFC 2104 HMAC-SHA256 using `--key-file` or `BASE_SIGNING_KEY`.
    #[arg(long, requires = "run")]
    pub sign: bool,

    /// Path to a regular file containing the HMAC signing key (defaults to BASE_SIGNING_KEY env var).
    #[arg(long = "key-file", value_name = "PATH", requires = "sign")]
    pub key_file: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct StateArgs {
    /// Optional session or worktree identifier (falls back to `BASE_SESSION` env var; omit for default slot).
    #[arg(long, global = true, value_name = "SESSION")]
    pub session: Option<String>,

    #[command(subcommand)]
    pub command: StateCommand,
}

#[derive(Debug, Subcommand)]
pub enum StateCommand {
    /// Show current work and the durable handoff.
    Show,
    /// Point current-work at an existing work item (and optionally bind an active run slug).
    Set {
        id: String,
        /// Optional active run slug under `.base/runs/` bound to this session for flight recording.
        #[arg(long, value_name = "RUN")]
        run: Option<String>,
    },
    /// Clear the current-work pointer without deleting the work item.
    Clear,
    /// Emit concise context suitable for a session-start hook.
    Context,
    /// List the default slot and all active named/worktree sessions.
    List,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Initialize the user-wide canon at BASE_HOME (normally ~/.base).
    #[arg(long, conflicts_with = "project")]
    pub global: bool,

    /// Install or refresh only bundled global library packs, preserving personal canon.
    #[arg(long, requires = "global")]
    pub packs_only: bool,

    /// Initialize a project in the selected directory even outside git.
    #[arg(long, conflicts_with = "global")]
    pub project: bool,

    /// Replace base-owned scaffold files that already exist.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct StartArgs {
    /// Library pack adopted after scaffolding.
    #[arg(long, value_name = "PACK", default_value = "software-delivery")]
    pub pack: String,

    /// Skip pack adoption and compile only the project overlay.
    #[arg(long, conflicts_with = "pack")]
    pub no_pack: bool,

    /// Preserve existing harness instruction and config files by moving them
    /// into the .base/native/ overlay before the first sync composes them.
    #[arg(long)]
    pub migrate_native: bool,

    /// Full canonical migration: preserve colliding root files in `.base/native/`,
    /// lift custom agents, skills, and rules into `.base/canon/`, import security deny rules, and sync.
    #[arg(long)]
    pub migrate: bool,

    /// Replace existing scaffold or generated-output conflicts.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Safely repair fixable issues (initialize missing global library or re-sync non-conflicting generated surfaces).
    #[arg(long)]
    pub fix: bool,
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    /// Validate and detect missing, stale, or modified output without writing.
    #[arg(long)]
    pub check: bool,

    /// Replace hand-modified generated output.
    #[arg(long)]
    pub force: bool,

    /// Preview unified diffs of pending generated-output changes without modifying disk.
    #[arg(long, conflicts_with = "force")]
    pub diff: bool,
}

#[derive(Debug, Args)]
pub struct WorkArgs {
    #[command(subcommand)]
    pub command: WorkCommand,
}

#[derive(Debug, Subcommand)]
pub enum WorkCommand {
    /// List work items.
    List {
        /// Filter by status.
        #[arg(long)]
        status: Option<WorkStatus>,
    },
    /// Create a work item.
    New {
        /// Short work-item title.
        title: String,
        /// Comma-separated tags.
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        /// Acceptance criterion. Repeat for multiple criteria.
        #[arg(long, value_name = "TEXT")]
        criterion: Vec<String>,
    },
    /// Print one work item by ID or folder name.
    Show { id: String },
    /// Move one work item to a workflow status.
    Move {
        /// Work-item ID or folder name.
        id: String,
        /// Target workflow status.
        status: WorkStatus,
        /// Human verdict required when moving to done.
        #[arg(long)]
        verdict: Option<WorkVerdict>,
        /// Run slug whose evidence backs this work-item transition.
        #[arg(long, value_name = "RUN")]
        run: Option<String>,
        /// Require a passing run report for this verifier suite under `--run` before marking done with pass.
        #[arg(long = "require-verifier", value_name = "SUITE", requires = "run")]
        require_verifier: Option<String>,
        /// Optional path to an HMAC signing key file when verifying signed `--require-verifier` receipts.
        #[arg(long = "key-file", value_name = "PATH", requires = "require_verifier")]
        key_file: Option<PathBuf>,
    },
    /// Render the kanban work board.
    Board,
}

#[derive(Debug, Args)]
pub struct LogArgs {
    /// Run slug. Omit to inspect repository history.
    pub slug: Option<String>,

    /// Export a tamper-evident compliance audit packet (.html, .json, or .md) with SHA-256 digests.
    #[arg(long, value_name = "PATH")]
    pub export: Option<PathBuf>,

    /// Verify audit packet integrity, verifier-gate bindings, and signed approval HMACs, failing non-zero on error.
    #[arg(long)]
    pub verify: bool,

    /// Path to a regular file containing the HMAC verification key (defaults to BASE_SIGNING_KEY env var).
    #[arg(long = "key-file", value_name = "PATH")]
    pub key_file: Option<PathBuf>,

    /// Trusted Ed25519 public key file path or inline string for verifying DSSE approvals & verifiers (merged with `[trust].trusted-keys`).
    #[arg(long = "public-key", value_name = "PATH_OR_KEY")]
    pub public_keys: Vec<String>,

    /// Fail verification if any stage-approval or bound verifier artifact is unsigned or cannot be verified with a key.
    #[arg(long = "require-signed")]
    pub require_signed: bool,
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Dry-run evaluate a pre-tool JSON payload (inline JSON, path, or `-` for stdin) across all enabled targets.
    #[arg(long, value_name = "JSON_OR_PATH")]
    pub simulate: Option<String>,

    /// Fail non-zero unless simulation yields this decision (`allow` or `deny`).
    #[arg(long, value_enum, requires = "simulate")]
    pub expect: Option<ExpectedDecision>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum ExpectedDecision {
    Allow,
    Deny,
}

#[derive(Debug, Args)]
pub struct ObserveArgs {
    #[command(subcommand)]
    pub command: ObserveCommand,
}

#[derive(Debug, Subcommand)]
pub enum ObserveCommand {
    /// Commit spooled telemetry into the append-only observe store.
    Ingest {
        /// Only commit events on or after this UTC date (`YYYY-MM-DD`).
        #[arg(long, value_name = "DATE")]
        since: Option<String>,
    },
    /// Render the outcome metrics for a window.
    Report {
        /// Output format.
        #[arg(long, value_enum, default_value_t = ReportFormat::Text)]
        format: ReportFormat,

        /// Start of the window (`YYYY-MM-DD`); defaults to 30 days ago.
        #[arg(long, value_name = "DATE")]
        since: Option<String>,

        /// Read another checkout without writing to it.
        #[arg(long, value_name = "PATH")]
        repo: Option<PathBuf>,
    },
    /// Attribute rule and skill context cost against observed denials.
    Attribution {
        /// Restrict the report to one rule id.
        #[arg(long, value_name = "ID")]
        rule: Option<String>,
    },
    /// Delete event partitions older than a cutoff, with a receipt.
    Prune {
        /// Cutoff date (`YYYY-MM-DD`); defaults to 90 days ago.
        #[arg(long, value_name = "DATE")]
        before: Option<String>,
        /// Report the plan without deleting anything.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ReportFormat {
    Text,
    Json,
    Html,
}

#[derive(Debug, Args)]
pub struct FleetArgs {
    #[command(subcommand)]
    pub command: FleetCommand,
}

#[derive(Debug, Subcommand)]
pub enum FleetCommand {
    /// Scan an organization from GitHub or an offline directory of checkouts.
    Scan {
        /// Organization name, used as the snapshot label.
        #[arg(long, value_name = "ORG")]
        org: String,

        /// Read `<dir>/<repo>` checkouts instead of calling GitHub.
        #[arg(long, value_name = "DIR")]
        offline: Option<PathBuf>,

        /// Reuse cached posture younger than 60 minutes.
        #[arg(long)]
        incremental: bool,
    },
    /// Render the current posture and the change since the previous scan.
    Report {
        /// Output format.
        #[arg(long, value_enum, default_value_t = FleetFormat::Html)]
        format: FleetFormat,

        /// Write the report to this path instead of stdout.
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
    },
    /// Plan or apply fixes for the latest fleet snapshot.
    Remediate {
        /// Apply automated upgrades (requires `--offline`).
        #[arg(long)]
        apply: bool,

        /// Plan only; the default. Conflicts with `--apply`.
        #[arg(long, conflicts_with = "apply")]
        plan: bool,

        /// Maximum number of repositories to mutate.
        #[arg(long, default_value_t = 10, value_name = "N")]
        max_prs: usize,

        /// Directory of local checkouts.
        #[arg(long, value_name = "DIR")]
        offline: Option<PathBuf>,
    },
    /// Check the fleet against an organization policy, or plan the rollout.
    Policy {
        /// Check compliance (the default).
        #[arg(long)]
        check: bool,

        /// Emit a plan-only rollout.
        #[arg(long, conflicts_with = "check")]
        rollout: bool,

        /// Policy pack id; must match the policy file.
        #[arg(long, value_name = "ID")]
        pack: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum FleetFormat {
    Html,
    Json,
}

#[derive(Debug, Args)]
pub struct RegistryArgs {
    #[command(subcommand)]
    pub command: RegistryCommand,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    #[command(subcommand)]
    pub command: RunCommand,
}

#[derive(Debug, Subcommand)]
pub enum RunCommand {
    /// Start a runner for a work item and record the attempt.
    Start {
        /// Work item id, e.g. `W-0075`.
        work_item: String,

        /// Declared runner name from `.base/runners/<name>.toml` (or `[run].default-runner`).
        #[arg(long, value_name = "NAME")]
        runner: Option<String>,

        /// Budget cap in USD; required.
        #[arg(long, value_name = "USD")]
        budget: Option<f64>,

        /// Token cap across all `cost.tick` events.
        #[arg(long, value_name = "N")]
        max_tokens: Option<u64>,

        /// Wall-clock cap in minutes.
        #[arg(long = "max-wall-minutes", value_name = "MIN")]
        max_wall_minutes: Option<u64>,

        /// Declared changed path for risk evaluation; repeatable.
        #[arg(long = "risk-path", value_name = "PATH")]
        risk_path: Vec<String>,

        /// Allow a high-risk tier to start.
        #[arg(long)]
        allow_high_risk: bool,

        /// Print the plan without creating a run.
        #[arg(long)]
        dry_run: bool,
    },
    /// Show the latest or named run.
    Status {
        /// Run slug; defaults to the latest run.
        run: Option<String>,
    },
    /// Abort an incomplete run.
    Abort {
        /// Run slug.
        run: String,

        /// Reason recorded on the receipt.
        #[arg(long, value_name = "TEXT")]
        reason: Option<String>,
    },
    /// Resume an interrupted or failed run, deduplicating events.
    Resume {
        /// Run slug.
        run: String,

        /// Budget cap in USD; required.
        #[arg(long, value_name = "USD")]
        budget: Option<f64>,

        /// Token cap across all `cost.tick` events.
        #[arg(long, value_name = "N")]
        max_tokens: Option<u64>,

        /// Wall-clock cap in minutes.
        #[arg(long = "max-wall-minutes", value_name = "MIN")]
        max_wall_minutes: Option<u64>,

        /// Runner override; defaults to the receipt's runner.
        #[arg(long, value_name = "NAME")]
        runner: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum RegistryCommand {
    /// Vendor a registry index and/or verify the vendored copy offline.
    Index {
        /// Local directory (or checkout) containing index.json and packs/.
        #[arg(long, value_name = "PATH")]
        from: Option<PathBuf>,

        /// Verify the vendored index offline.
        #[arg(long)]
        verify: bool,

        /// Trusted Ed25519 public key file or inline string for `index.json.dsse`.
        #[arg(long = "public-key", value_name = "PATH_OR_KEY")]
        public_keys: Vec<String>,
    },
    /// Publish a sealed pack into a registry index and sign it.
    Publish {
        /// Path to the pack root (the directory containing pack.md).
        #[arg(long, value_name = "PATH")]
        pack: PathBuf,

        /// Index directory (defaults to `.base/registry/index`).
        #[arg(long, value_name = "DIR")]
        index: Option<PathBuf>,

        /// Path to an Ed25519 secret key file (or set `BASE_ATTEST_KEY`).
        #[arg(long = "key-file", value_name = "PATH")]
        key_file: Option<PathBuf>,

        /// Print the planned change without writing anything.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Args)]
pub struct HookArgs {
    #[command(subcommand)]
    pub command: HookCommand,
}

#[derive(Debug, Subcommand)]
pub enum HookCommand {
    #[command(name = "capabilities")]
    Capabilities {
        /// Require this executable's package version to satisfy a semantic-version range.
        #[arg(long, value_name = "RANGE")]
        require: Option<String>,

        /// Require a named hook-protocol feature.
        #[arg(long = "require-feature", value_name = "FEATURE")]
        require_features: Vec<String>,
    },
    #[command(name = "pre-tool")]
    PreTool {
        #[arg(long)]
        target: crate::config::Target,

        #[arg(long, default_value = "main")]
        default_branch: String,
    },
    #[command(name = "policy")]
    Policy {
        id: String,

        #[arg(long)]
        target: crate::config::Target,
    },
    /// Hook Protocol v2 fail-open post-tool session flight recorder.
    #[command(name = "observe")]
    Observe {
        #[arg(long)]
        target: crate::config::Target,
    },
    /// Backward-compatible entrypoint for already-rendered Claude surfaces.
    #[command(name = "claude-pre-tool")]
    ClaudePreTool {
        #[arg(long, default_value = "main")]
        default_branch: String,
    },
}

#[derive(Debug, Args)]
pub struct KeygenArgs {
    /// Output secret key file path (also writes `<PATH>.pub`). Omit to print to stdout.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,

    /// Optional signer principal or label embedded in JSON output.
    #[arg(long, value_name = "LABEL")]
    pub label: Option<String>,

    /// Overwrite existing key files at `--out`.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ReceiptTierArg {
    #[value(name = "self-asserted")]
    SelfAsserted,
    #[value(name = "local-signed")]
    LocalSigned,
    #[value(name = "ci-issued")]
    CiIssued,
}

#[derive(Debug, Args)]
pub struct AttestArgs {
    #[command(subcommand)]
    pub command: AttestCommand,
}

#[derive(Debug, Subcommand)]
pub enum AttestCommand {
    /// Create and optionally sign an in-toto/DSSE receipt for a git diff.
    Create(AttestCreateArgs),
    /// Offline-verify a DSSE change receipt and emit per-axis AR4SI output.
    Verify(AttestVerifyArgs),
    /// Reconcile GitHub merged PR history and rulesets against signed change receipts.
    Reconcile(AttestReconcileArgs),
    /// Print and validate the five canonical diff SHA-256 test vectors.
    Vectors,
}

#[derive(Debug, Args)]
pub struct AttestCreateArgs {
    /// Git base ref for the change diff (defaults to `HEAD~1`, or empty tree on root commits).
    #[arg(long, default_value = "HEAD~1", value_name = "REF")]
    pub base: String,

    /// Git head ref for the change diff.
    #[arg(long, default_value = "HEAD", value_name = "REF")]
    pub head: String,

    /// Ed25519 secret key file (or set BASE_ATTEST_KEY env var).
    #[arg(long = "key-file", value_name = "PATH")]
    pub key_file: Option<PathBuf>,

    /// Issuer trust tier (`self-asserted`, `local-signed`, or `ci-issued`).
    #[arg(long, value_enum, default_value_t = ReceiptTierArg::LocalSigned)]
    pub tier: ReceiptTierArg,

    /// Optional GitHub merge-commit or merge-group SHA bound into subject digests.
    #[arg(long = "merge-group", value_name = "SHA")]
    pub merge_group: Option<String>,

    /// Optional merge strategy annotation (`squash`, `rebase`, or `merge`).
    #[arg(long = "merge-strategy", value_name = "STRATEGY")]
    pub merge_strategy: Option<String>,

    /// Optional pull request number associated with the change.
    #[arg(long, value_name = "NUMBER")]
    pub pr: Option<u64>,

    /// Override repository identifier (`owner/repo` or `host/owner/repo`).
    #[arg(long = "repo-name", value_name = "REPO")]
    pub repo_name: Option<String>,

    /// Coding harness name (`claude-code`, `cursor`, `codex`, `copilot`, `gemini-cli`, `antigravity`).
    #[arg(long, value_name = "NAME")]
    pub harness: Option<String>,

    /// Self-asserted model identifier (always marked `self_asserted`).
    #[arg(long, value_name = "MODEL")]
    pub model: Option<String>,

    /// Approving human reviewer identifier.
    #[arg(long, value_name = "HUMAN")]
    pub approver: Option<String>,

    /// Approval credential source (`scm-pr`, `passkey`, or `manual`).
    #[arg(
        long = "approval-source",
        default_value = "scm-pr",
        value_name = "CREDENTIAL"
    )]
    pub approval_source: String,

    /// Signer principal label.
    #[arg(long, value_name = "ID")]
    pub principal: Option<String>,

    /// Observed CI check result (`<id>=<exit_code_or_pass|fail>`), repeatable.
    #[arg(long = "check-result", value_name = "ID=RESULT")]
    pub check_result: Vec<String>,

    /// Harvest verifiers, approvals, and session flight-recorder evidence automatically from `.base/runs/<RUN>/`.
    #[arg(long, value_name = "RUN")]
    pub run: Option<String>,

    /// Write DSSE JSON receipt to this file path.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct AttestVerifyArgs {
    /// Path to the DSSE receipt JSON file.
    #[arg(value_name = "FILE")]
    pub file: PathBuf,

    /// Trusted Ed25519 public key file path or inline `base-ed25519-public-v1:...` string.
    #[arg(long = "public-key", value_name = "PATH_OR_KEY")]
    pub public_keys: Vec<String>,

    /// Require at least this issuer tier (`local-signed` or `ci-issued`).
    #[arg(long = "require-tier", value_enum)]
    pub require_tier: Option<ReceiptTierArg>,

    /// Recompute expected tree/diff from git using `--base` and `--head`.
    #[arg(long, value_name = "REF")]
    pub base: Option<String>,

    /// Head git ref paired with `--base`.
    #[arg(long, value_name = "REF")]
    pub head: Option<String>,

    /// Explicit expected `gitTree` SHA to verify against the receipt subject.
    #[arg(long = "expected-tree", value_name = "SHA")]
    pub expected_tree: Option<String>,

    /// Explicit expected canonical `diffSha256` to verify against the receipt subject.
    #[arg(long = "expected-diff", value_name = "SHA256")]
    pub expected_diff: Option<String>,

    /// Explicit expected `mergeGroup` SHA to verify against the receipt subject.
    #[arg(long = "expected-merge-group", value_name = "SHA")]
    pub expected_merge_group: Option<String>,

    /// Require at least one valid, non-expired approval matching `diffSha256`.
    #[arg(long = "require-approval")]
    pub require_approval: bool,

    /// Require a WebAuthn/passkey-credential approval (`credential == "passkey"`).
    #[arg(long = "require-passkey")]
    pub require_passkey: bool,

    /// Require vendor/TEE-attested model identity (fails honestly while harnesses are self-asserted).
    #[arg(long = "require-model-attested")]
    pub require_model_attested: bool,

    /// Maximum accepted receipt age in hours.
    #[arg(long = "max-age-hours", value_name = "HOURS")]
    pub max_age_hours: Option<u64>,
}

#[derive(Debug, Args)]
pub struct AttestReconcileArgs {
    /// GitHub repository (`owner/repo`) to query via `gh api`.
    #[arg(long, value_name = "OWNER/REPO")]
    pub repo: Option<String>,

    /// Offline SCM snapshot JSON file (alternative to `--repo`).
    #[arg(long, value_name = "JSON")]
    pub input: Option<PathBuf>,

    /// Reconcile a directory of per-repository SCM snapshot + receipt bundles into an org-wide fleet rollup.
    #[arg(long, value_name = "DIR")]
    pub fleet: Option<PathBuf>,

    /// Target branch name (defaults to repository default branch).
    #[arg(long, value_name = "BRANCH")]
    pub branch: Option<String>,

    /// Lookback window in days for merged PR reconciliation.
    #[arg(long, default_value_t = 90, value_name = "DAYS")]
    pub days: u32,

    /// Directory of `*.json` DSSE receipts to match against merged PRs.
    #[arg(long, value_name = "DIR")]
    pub receipts: Option<PathBuf>,

    /// Trusted Ed25519 public key file path or inline string for verifying receipts.
    #[arg(long = "public-key", value_name = "PATH_OR_KEY")]
    pub public_keys: Vec<String>,

    /// Write rendered packet to `.html`, `.md`, or `.json`.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,

    /// Exit non-zero unless populationCompleteness is `affirming`.
    #[arg(long = "fail-on-gaps")]
    pub fail_on_gaps: bool,
}

#[derive(Debug, Args)]
pub struct UpgradeArgs {
    /// Fail non-zero if the repository still needs a schema upgrade without modifying disk.
    #[arg(long)]
    pub check: bool,

    /// Preview the migration without modifying disk.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    /// Target schema version (3 or 4); defaults to 3.
    #[arg(long, value_name = "N")]
    pub to: Option<u32>,
}

#[derive(Debug, Args)]
pub struct ScmArgs {
    #[command(subcommand)]
    pub command: ScmCommand,
}

#[derive(Debug, Subcommand)]
pub enum ScmCommand {
    /// Export an authoritative GitHub Repository Ruleset JSON compiled from `.base/base.toml`.
    Export(ScmExportArgs),
    /// Drift-check live or snapshot SCM branch protection against `.base/base.toml`'s `[scm]` contract.
    Check(ScmCheckArgs),
}

#[derive(Debug, Args)]
pub struct ScmExportArgs {
    /// Write compiled GitHub Ruleset JSON to this path (defaults to stdout).
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ScmCheckArgs {
    /// GitHub repository (`owner/repo`) to query via `gh api`.
    #[arg(long, value_name = "OWNER/REPO")]
    pub repo: Option<String>,

    /// Offline SCM snapshot or BranchProtectionPosture JSON file (alternative to `--repo`).
    #[arg(long, value_name = "JSON")]
    pub snapshot: Option<PathBuf>,
}
