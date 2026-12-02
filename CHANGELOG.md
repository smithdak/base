# Changelog

All notable changes to Base are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [3.0.1] - 2026-12-02

### Security (v3.0.1 hardening)

- Registry `vendor`, `verify`, and lock writes refuse symlink/reparse redirection under
  `.base/registry`.
- `base pack check` and `base adopt` reject a pack whose `requires-base` excludes the running binary.
- `base adopt <id> --upgrade --force` migrates an already-adopted v1 pack to v2 at the same version,
  replacing the vendored copy and rehashing the lockfile.
- Regression tests: `tests/hardening.rs`, `tests/pack_migrate.rs`.

### Performance

- Observe ingest batches per partition instead of opening the file per event: 1,000,000 synthetic
  events now ingest in **10.6 s** on the reference machine (was 904 s in v3.0.0), with the same
  redaction, dedupe, spool-drain, and reparse assertions.

## [3.0.0] - 2026-12-02

The fourth pillar: **outcomes**. Base now records what a repository actually delivered and what a
supervised run cost, without requiring a hosted service.

### Added

- **Observe** (`base.event/v1`, `base.metrics/v1`): `base observe ingest`, `report`
  (text/JSON/HTML), `attribution`, and `prune`, with fail-closed redaction, closed event attribute
  sets, receipt-bound metric events, `missing_input` for empty cost series, and retention.
- **Fleet** (`base fleet scan|report|remediate|policy`): offline snapshots, incremental cache,
  change reporting since the previous scan, capped and scoped remediation plans, and a versioned
  organization policy gate.
- **Registry** (`base.registry/v1`): `base registry index --from/--verify` vendors a git-backed index
  and verifies pack digests, `requires-base`, DSSE signatures, and an anti-rollback lock fully
  offline; `base registry publish` signs the exact index bytes.
- **Run supervisor** (`base.runner/v1`): `base run start|status|resume|abort`, streaming budget
  enforcement (USD, tokens, wall clock) with process-tree kill, risk tiers, event deduplication on
  resume, and receipts.
- **Pack manifest v2** (`base.pack/v2`): schema, `requires-base`, dependencies, provenance, and a
  self-referential tree checksum; `base pack seal [--to-v2]`.
- **Config v4 tables**: `[observe]` (+pricing), `[fleet]`, `[run]` (+runners, risk-tiers),
  `[budget]`, `[registry]`; `base upgrade --to 4` is atomic, idempotent, and never enables a feature.
- **DeepSeek Harness adapter** (`integrations/dsh/`): canon-export probe stream; live mode gated.

### Changed

- `base upgrade` accepts `--to 3|4`; downgrades and unknown targets are refused.
- Runner budgets narrow to `min(flag, [budget].*)`; a flag can never raise a configured cap.

### Security

- Audit #2 fixed: process-tree kill and bounded stderr; abort kills a live runner and its receipt
  wins; resume carries prior spend; token overflow saturates and negative USD is rejected; prune
  parses dates; schema v4 hydrates `base.lock`; observe opt-out is enforced; redaction fails closed;
  registry path traversal and fail-open locks are closed; vendor and seal are atomic.

### Known gaps (do not treat as shipped)

- **S5 live DSH end-to-end is unverified** — no `dsh` CLI exists in the reference environment; only
  the probe path is proven.
- Live GitHub fleet operations are implemented but unverified (no token).
- Registry control-plane symlinks, `pack check`/`adopt` `requires-base`, and the note below remain
  residual risks (see `docs/REGISTRY.md`).
- Low-risk stage-gate **auto-approval is not wired**; `done` remains human-only.
- Observe ingest measured ~1,100 events/s; 1M events take ~15 minutes (v3.1 performance follow-up).
- Mutation-score and fuzz gates require native Linux CI and remain unproven locally.

## [2.0.0] - 2026-12-02

### Breaking Changes & Schema v3 (`D-044`)

- **Intent vs. Lockfile split (`.base/base.toml` `version = 3` + `.base/base.lock` `version = 1`):** `.base/base.toml` now holds strictly human-authored intent (`targets`, `default_branch`, `gates`, `[security]`, `[trust]`, `[mcp]`, `[scm]`, `[context]`, and `[[packs]]` declarations), while machine-owned pack hashes, pack signature provenance, and `[generated]` surface hashes live in `.base/base.lock`. New repositories default to `version = 3` and `requires-base = ">=2.0.0, <3.0.0"`.
- **Atomic `v1.x -> v2.0` migration (`base upgrade [--check] [--dry-run]`):** Legacy `version = 2` repositories remain readable and migrate cleanly to `version = 3` + `.base/base.lock` in one command.
- **Hook Protocol `2` (`D-046`):** `base __hook capabilities` now reports `protocol: 2` with features `["pre-tool", "policy", "observe", "trust-v2"]` (backward-compatible with protocol `1` feature probes).
- **GitHub Action `@v2` (`action.yml`):** `version: latest` now resolves `v2.*` releases and adds `public-key`, `attest-receipt`, `require-tier`, `scm-check`, `scm-snapshot`, and `upgrade-check` inputs.

### Added

- **Unified three-pillar messaging (`D-043`):** Standardized top-level positioning across `README.md`, `docs/SPEC.md`, `docs/README.md`, `website/index.html`, `Cargo.toml`, and `action.yml` around **workflows, guardrails, and proof**.
- **Canonical Capability IR, path-scoped rules, context budgets, declarative MCP, & sandboxes (`D-045`):**
  - Added `src/capability.rs` mapping portable capabilities (`fs.read`, `fs.write`, `shell.exec`, `git.push`, `mcp.call`, `net.fetch`, `web.search`) and adapter profiles across all six targets.
  - Added optional `paths:` globs on canonical rules compiling natively to `.claude/rules/<id>.md`, `.cursor/rules/<id>.mdc`, and `.github/instructions/<id>.instructions.md` (with honest advisory scope on `AGENTS.md`), plus `base ingest --scaffold` lifting of `paths`/`globs`/`applyTo`.
  - Added always-on context token-budget auditing (`context_budget` and `[context].max-always-on-tokens`) in `base check`.
  - Added secret-free declarative `[mcp.<server>]` (`command`/`args` or `url`, `env-vars` names only) compiling to `.mcp.json`, `.cursor/mcp.json`, `.vscode/mcp.json`, `.gemini/settings.json`, and `.codex/config.toml`.
  - Added `[security.sandbox]` postures compiling natively to `.claude/settings.json` (`sandbox`) and `.codex/config.toml` (`sandbox_mode`).
- **Session flight recorder & multi-worktree/session state (`D-046`):**
  - Added fail-open `base __hook observe --target <target>` wired to `PostToolUse`/`AfterTool`/`afterShellExecution` recording secret-free JSONL telemetry in `.base/runs/<slug>/session.jsonl`, and extended control-plane protection to `.base/base.lock`, `.mcp.json`, `.cursor/mcp.json`, `.vscode/mcp.json`, and `.codex/config.toml`.
  - Added `--session <ID>` (plus `BASE_SESSION`), `base state set <id> --run <slug>`, and `base state list` for parallel multi-worktree/multi-agent sessions under `.base/state/sessions/<id>/`.
- **Unified asymmetric Ed25519 DSSE proof graph & signed packs (`D-047`):**
  - Unified `base verify --run --sign`, `base approve --sign`, `base log --verify [--public-key]`, and `base attest` on Ed25519 in-toto/DSSE (`ed25519-dsse` + companion `.dsse.json` statements, alongside legacy `hmac-sha256` verification) and scrubbed `BASE_ATTEST_KEY` from verifier child environments.
  - Added `[trust]` policy (`trusted-keys`, `require-tier`, `require-approval`, `require-verifier-signature`, `require-signed-packs`, `allowed-pack-signers`) honored automatically by `base log --verify`, `base attest verify`, and `base adopt`.
  - Added `base attest create --run <slug>` auto-harvesting verifier checks, approvals, harness identity, and `session.jsonl` exhibit hash into DSSE change receipts.
  - Added optional `capabilities` manifests in `pack.md`, `base pack sign` (`pack.dsse.json`), `base pack check --public-key --require-signed`, and `base adopt --require-signed --public-key` enforcement.
- **Forge/SCM governance & fleet reconciliation/remediation (`D-048`):**
  - Added declarative `[scm]` contracts plus `base scm export` (GitHub Repository Rulesets JSON) and `base scm check [--repo | --snapshot]`.
  - Added `base attest reconcile --fleet <DIR>` org-wide population reconciliation packets (JSON/Markdown/HTML) and `base ingest --fleet --remediate` prioritized GitOps remediation plans.

## [1.0.1] - 2026-11-29

### Security & Integrity

- **Signed, monotonic verifier receipts (`base verify --sign [--key-file]`, `D-042`):** Added repository-monotonic `sequence` numbers, `git_head`, `suite_sha256`, non-future `finished_at` validation, and canonical `base-verifier-v1` HMAC-SHA256 signatures to verifier receipts; `base log --verify --require-signed` now fails if any approval-bound verifier receipt is unsigned or tampered, and `BASE_SIGNING_KEY` is scrubbed from policy/verifier child processes.
- **Stage-gate & control-plane hardening:** `base approve` rejects agent session environments unless `--sign` is provided; `pending_gate_reason` verifies `- request-sha256:` against `.request` bytes and fails closed on config/symlink errors; pre-tool hooks write-protect control-plane configs (`.base/base.toml`, `.base/packs/**`, `.base/native/**`, harness hook/settings files) and responded `.request` files while tightening `deny_unknown_fields` upgrade diagnostics.
- **Fail-closed hook containment & adapter accuracy:** Wrapped `base __hook pre-tool` in panic/error containment emitting target-native deny JSON across targets, added `"onFailure": "block"` and `MultiEdit` matching to Claude Code hooks, fixed UTF-8 multibyte slicing panic in `strip_extended_prefix`, and downgraded Cursor `GateKind::StageApproval` fidelity to `partial-hook`.
- **Bypass closures across shell, interpreters, Git, MCP, Windows ADS, & symlinks:** Prioritized enclosing `.base/base.toml`/`.base/` over nested `.git` in `find_project_root`, added interpreter inline-script heuristics (`python -c`, `node -e`, `perl -e`, `ruby -e`), `rsync`/`find` mutators, `git -c` alias/remote config and `send-pack` inspection, `plugin_*` and mutating-verb checks for `mcp.<server>.mode = "read-only"`, NTFS ADS/`:stream` and trailing-dot stripping, `.git`/`git~1` pack validation, `file://` URI and PowerShell/pwsh support, and symlink-safe reads in `state.rs` and `start --migrate-native`.

### Fixed

- **Default-branch auto-detection:** `base init --project` and `base start` now auto-detect `origin/HEAD`, single local branches (`master`, `trunk`, `develop`), or `init.defaultBranch` on fresh initialization; `base doctor` warns on mismatch.
- **Adoption, sync & CI hardening:** Preserved `[[packs]].ref` during `base adopt --upgrade` and `--check-updates`, locked Git pack fetches to `BatchMode=yes` and safe protocols, made `init --force` preserve `.base/base.toml`, self-healed CRLF drift cleanly in `base sync`, added `.base/.gitattributes` (`* -text`), constrained `action.yml` `latest` to `v1.*` and `require-signed` to imply `verify-log`, pinned GitHub Actions to commit SHAs, and added release verification + build provenance attestations.

## [1.0.0] - 2026-11-29

### Added

- **`v1.0.0` General Availability Contract Freeze (`W-0043`, `D-041`):** Freezes `.base/base.toml` schema `version = 2` (default `requires-base = ">=1.0.0, <2.0.0"`), canonical frontmatter schemas, hook protocol `1` (`pre-tool`, `policy`), the HMAC-SHA256 v1 signing payload, and all 15 CLI verbs + `--json` top-level keys under SemVer `1.x` compatibility guarantees, verified by new `v1_0_*` regression contract tests in `tests/cli.rs`.
- **Multi-channel Windows, macOS & Linux packaging (`W-0044`, `D-041`):** Adds Scoop (`bucket/base.json`) and WinGet 1.6 manifests (`winget/smithdak.Base*.yaml`) alongside Homebrew (`Formula/base.rb`) in `smithdak/homebrew-tap`, ships `CHANGELOG.md` in `Cargo.toml` crate tarballs, and adds strict tag validation plus `BASE_VERSION` / `BASE_INSTALL_DIR` environment-variable parity to `scripts/install.ps1` and `scripts/install.sh`.
- **GitHub Action `@v1` Marketplace Readiness (`W-0044`, `D-041`):** Updates [`action.yml`](action.yml), docs, website, and `smithdak/base-packs` CI examples to `smithdak/base@v1` with floating `v1` tag pointing to `v1.0.0` (while preserving `v0` at `v0.9.0`).

### Changed

- Updated [`docs/SPEC.md`](docs/SPEC.md) (`v1.0` General Availability & SemVer Compatibility Contract), [`docs/UPGRADING.md`](docs/UPGRADING.md) (`v0.x -> v1.0` bridge upgrade guide), [`docs/README.md`](docs/README.md), [`docs/DECISIONS.md`](docs/DECISIONS.md) (`D-041`), [`README.md`](README.md), and [`website/index.html`](website/index.html) (`v1.0.0 GA`).

## [0.9.0] - 2026-11-29

### Added

- **Pack provenance & update checks (`base adopt [<pack>] --check-updates`, `W-0040`, `D-040`):** Records optional validated `source` and `ref` provenance in `PackRecord` (`.base/base.toml`), reuses recorded provenance automatically in `--check-updates` and `--upgrade`, caches multi-pack upstream clones, detects upstream semver upgrades / same-version tampering / local drift read-only, and hardens `git` invocations with `--` and leading-dash validation.
- **Generated-output diff preview (`base sync --diff`, `W-0041`, `D-040`):** Previews CRLF-normalized unified line diffs (bounded LCS) and binary diffs for pending adds, modifications, and stale-file removals without modifying disk (`--check --diff` exits non-zero on drift).
- **Shell completions (`base completions <shell>`, `W-0041`, `D-040`):** Generates `bash`, `elvish`, `fish`, `powershell`, and `zsh` completion scripts from the live Clap CLI definition outside any project.
- **Expanded `smithdak/base-packs` catalog (`v1.2.0`, `W-0042`):** Added CI-verified `incident-response` (`1.0.0`) and `release-engineering` (`1.0.0`) operating-model packs alongside `security-review`, `soc2-delivery`, and `pr-governance`.

### Changed

- Updated `tests/spec.rs`, `docs/SPEC.md` (`v0.9` contract, fifteen verbs), `docs/DECISIONS.md` (`D-040`), and default `requires-base` requirement to `>=0.9.0, <0.10.0`.

## [0.8.0] - 2026-11-29

### Added

- **Evidence-gated approvals & work verdicts (`W-0037`, `D-039`):** Optional `require-verifier = "<suite>"` on `[[gates]]` in `.base/base.toml`, `base approve <run> <gate> --require-verifier <suite>`, and `base work move <id> done --verdict pass --run <slug> --require-verifier <suite>` block approval/closure unless the **latest** verifier run in `.base/runs/<slug>/evidence/verifications/` passed all checks (stale passes before a newer failure are rejected; `--deny` remains allowed without passing checks).
- **Content-bound & HMAC-SHA256 signed approvals (`W-0038`, `D-039`):** `base approve` binds `request-sha256`, `required-verifier`, `evidence-path`, `evidence-sha256`, and `git-head` to non-symlink request/proof files and supports pure-Rust RFC 2104 HMAC-SHA256 signing via `--sign [--key-file <PATH>]` or `BASE_SIGNING_KEY`.
- **Authoritative audit verification (`base log --verify [--key-file <PATH>] [--require-signed]`, `W-0038`, `D-039`):** Verifies pack hashes, sync drift, request/evidence SHA-256 bindings, cross-gate path correspondence, `require-verifier` satisfaction, HMAC-SHA256 signatures, and `.base/history.jsonl` integrity with non-zero exit on tampering or failure.
- **GitHub Action Release/Compliance Gate Mode (`W-0039`):** [`action.yml`](action.yml) adds `doctor`, `verify-log`, `require-signed`, `signing-key`, and `audit-packet-path` inputs plus `audit-posture` and `root-digest` outputs.

### Changed

- Updated `tests/spec.rs`, `docs/SPEC.md` (`v0.8` contract), `docs/DECISIONS.md` (`D-039`), and default `requires-base` requirement to `>=0.8.0, <0.9.0`.

## [0.7.0] - 2026-11-29

### Added

- **Canonical migration scaffolding (`base ingest --scaffold <DIR>` and `base start --migrate`, `W-0034`, `D-038`):** Lifts non-generated custom agents (Markdown and Codex TOML), skills with sibling resource files, and standalone custom rules (`.cursor/rules/*.mdc`, `.claude/rules/*.md`, `.agents/rules/*.md`) into schema-validated YAML canon; resolves skill-vs-pipeline ID collisions with `-skill`; imports valid `Read`/`Edit`/`Write`/`Bash` deny rules into `[security]`; and archives original files safely under `.base/native/migrated/`.
- **Fleet baseline & regression diffing (`base ingest <dir> --fleet --baseline <SNAPSHOT> [--fail-on-regression]`, `W-0035`, `D-038`):** Compares live fleet governance audits against prior JSON snapshots across average/dimension scores, coverage %, and per-repo gains/regressions in JSON, Markdown, filterable HTML reports, and [`action.yml`](action.yml).
- **Installation & project diagnostics (`base doctor [--fix]`, `W-0035`, `D-038`):** Runs 4 environment checks and 7 project checks (`cli-version`, `base-on-path`, `git-tooling`, `global-home`, `project-config`, `packs-integrity`, `canon-composition`, `sync-drift`, `work-and-state`, `git-branch`, `security-and-hooks`), safely initializing missing global libraries or running non-forced `base sync` with `--fix`.

### Changed

- Updated `tests/spec.rs`, `docs/SPEC.md` (`v0.7` contract, fourteen verbs), and default `requires-base` requirement to `>=0.7.0, <0.8.0`.

## [0.6.0] - 2026-11-29

### Added

- Declarative **`[security]` runtime guardrails** (`W-0032`, `D-037`) in `.base/base.toml`: `protected-paths` (write/patch/shell-mutation protection), `deny-read-paths` (secret-boundary read/search/shell protection), `deny-commands` (structural argv guard with compound shell segmentation, wrapper stripping, and short-flag cluster expansion), and `[security.mcp.<server>]` policies (`unrestricted`, `read-only`, `allowlist`, `allow-tools`, `deny-tools`).
- Cross-harness compilation of `[security]` rules into pre-tool hook matchers (`Read`/`Grep`/`Glob`, file writes, shell commands, and MCP namespaces across Claude Code, Codex, Copilot, Gemini CLI, and Antigravity `call_mcp_tool`; Cursor shell execution via `beforeShellExecution`), plus Claude `permissions.deny`, Codex `.codex/rules/base.rules` `prefix_rule` entries, and `## Security Policy` summaries.
- **Policy dry-run simulation (`base check --simulate <JSON_OR_PATH> [--expect allow|deny]`, `W-0033`)** supporting both harness payloads and canonical shorthand inputs, reporting per-target interception fidelity honestly across all enabled targets in JSON or human tables.
- ReDoS-free linear-time glob matcher and traversal/symlink-aware `normalize_repo_path` helper in `src/integrity.rs`.

### Changed

- Updated repository `requires-base` contract and default project requirement to `>=0.6.0, <0.7.0`, and dogfooded `[security]` secret-boundary and destructive-command rules in `.base/base.toml`.

## [0.5.0] - 2026-11-28

### Added

- First-class **Gemini CLI (`gemini`)** and **Google Antigravity (`antigravity`)** adapters (`W-0030`, `W-0031`, `D-036`) sharing root `AGENTS.md` (wired via `.gemini/settings.json` `context.fileName: ["AGENTS.md", "GEMINI.md"]`) and open `.agents/skills/` alongside native `.gemini/agents/*.md`, `.gemini/settings.json` hooks (`SessionStart`, `BeforeTool`, `AfterTool`, `SessionEnd`), and direct Antigravity `.agents/hooks.json` workspace hooks (`SessionStart`, `PreToolUse`, `PostToolUse`).
- Runtime `base __hook` protocol support for Gemini CLI tool/context payloads (`run_shell_command`, `write_file`, `replace`, `mcp_github_*`) and Antigravity camelCase `toolCall` payloads (`run_command`, `write_file`, `write_to_file`, `create_file`, `edit_file`, `replace_file_content`, `multi_replace_file_content`, wrapped `call_mcp_tool`, `injectSteps`, explicit `{"decision": "allow"}`/`deny`, `{}` on `PostToolUse`).
- Native migration overlay allowlist entries for `.gemini/settings.json` and `.agents/hooks.json` with anti-disable guards and deduplicated array merges.
- Multi-harness `base ingest` and `--fleet` detection/deduplication for Gemini CLI (`.gemini/`, `GEMINI.md`) and Antigravity (`.agents/hooks.json`, `.agents/rules/*.md`, `.agents/plugins/*/plugin.json`) with ancestor symlink protection.

### Changed

- Added `gemini` and `antigravity` to default `targets` (`[claude, codex, copilot, cursor, gemini, antigravity]`) and bumped repository `requires-base` contract to `>=0.5.0, <0.6.0`.

## [0.4.0] - 2026-11-28

### Added

- Multi-repo **Fleet Governance Audit** (`base ingest <dir> --fleet [--report] [--min-score]`, `W-0027`, `D-034`) with non-symlink workspace discovery, coverage & risk rollups, and interactive filterable HTML executive fleet scorecards.
- Auditor-ready **Compliance Audit Packet** (`base log [<slug>] --export <PATH>`, `W-0028`, `D-035`) verifying SHA-256 digests across vendored packs and generated harness surfaces, stage-approval gates, work-item verdicts, and verifier runs into HTML/JSON/Markdown with a canonical `root_digest`.
- Fleet support (`fleet: true`) in [`action.yml`](action.yml), automated GitHub Pages showcase + live scorecard publishing ([`.github/workflows/pages.yml`](.github/workflows/pages.yml), [`website/index.html`](website/index.html)), and refreshed `docs/SPEC.md` (`v0.4` contract, `W-0029`).

### Changed

- Updated repository `requires-base` contract and default project requirement to `>=0.4.0, <0.5.0`.

## [0.3.2] - 2026-11-28

### Added

- `base ingest --min-score <0..=100>` CI governance gate (`W-0026`, `D-033`), always emitting `--json`, `--report`, and `--run` artifacts before exiting non-zero when `scorecard.overall` falls below the threshold.
- First-party Composite GitHub Action ([`action.yml`](action.yml)) validating `base check` + `base sync --check`, computing the governance scorecard, enforcing optional `min-score`, writing `$GITHUB_STEP_SUMMARY`, and optionally posting/updating sticky PR scorecard comments.
- SHA-256-verified 1-line installers (`scripts/install.sh` and `scripts/install.ps1`) that verify downloaded release archives against `SHA256SUMS.txt`.

## [0.3.1] - 2026-11-28

### Fixed

- `base ingest` now reads `[generated]` keys from `.base/base.toml` to deduplicate Base-managed compiled projections across Claude, Codex, Copilot, and Cursor targets, eliminating false cross-target agent sprawl and manual-migration penalties on Base-governed repositories (`W-0025`).

### Changed

- Updated dependencies via Dependabot (`dirs` `7.0.0`, `sha2` `0.11.2`, `serde` `1.0.229`, `serde_json` `1.0.154`, `walkdir` `2.5.1`).
- Closed delivery work items `W-0020` through `W-0024` with recorded `pass` verdicts and resolved the historical `2026-08-24-merge-onboarding-stack` `plan-approval` request.

## [0.3.0] - 2026-11-28

### Added

- Direct pack adoption and upgrade from local directories and Git repositories via
  `base adopt <pack> --from <PATH|GIT_URL> [--ref <REF>]` with pre-adoption canonical validation
  (`D-032`).
- Zero-setup multi-harness `base ingest` discovering Claude Code, Cursor, Codex, and GitHub Copilot
  surfaces with a deterministic Governance & Sprawl `Scorecard` and `--report <path>` standalone
  HTML / Markdown executive scorecard export (`D-031`).
- Native **Cursor** adapter (`Target::Cursor`) compiling `.cursor/rules/base.mdc`,
  `.cursor/agents/<id>.md`, `.cursor/skills/<id>/SKILL.md`, and `.cursor/hooks.json`
  (`sessionStart`, `beforeShellExecution`, `afterShellExecution`, `sessionEnd`) with
  `.base/native/` overlay support and honest shell-hook fidelity reporting (`D-030`).
- `[package.metadata.binstall]` in `Cargo.toml` and prebuilt binary install instructions in
  `README.md`.
- Cross-platform GitHub Actions CI (`fmt`, `clippy`, `test`, `base sync --check`, `base check`, and
  `cargo audit`) across Ubuntu, macOS, and Windows.
- Tag-triggered GitHub Release workflow publishing prebuilt binaries and `SHA256SUMS.txt` for Linux,
  macOS (Apple Silicon and Intel), and Windows.
- Dependabot configuration (`cargo` and `github-actions`), `SECURITY.md`, `CHANGELOG.md`, and
  `*.local.json` ignore rule.

### Fixed

- `base canon new --pack <id>` no longer requires running inside an initialized Base project or Git
  repository when scaffolding into the global pack library.

## [0.2.0] - 2026-08-27

### Added

- Cross-harness operating-model core (`version = 2` config schema) compiling canon into native
  surfaces for Claude Code, Codex, and GitHub Copilot.
- Versioned, hash-pinned repository packs (`.base/packs/`) with `base adopt <pack> [--upgrade]` and
  bundled `software-delivery` `1.2.0` pack.
- First-class canonical `skills/` (with byte-preserving resources), `policies/`, and `verifiers/`
  with typed `pass | fail | inconclusive` outcomes and isolated process-group / Job Object execution.
- One-command repository onboarding via `base start` (including `--migrate-native` brownfield
  coexistence via `.base/native/`).
- Canon authoring helpers (`base canon new` and `base canon list`) and pack scaffolding/validation
  (`base pack new` and `base pack check`).
- Capability-first ingestion engine (`base ingest`) and `/migrate` redesign pipeline.
- Cross-session continuity via `.base/state/` (`current-work` and validated `handoff.md`), team-safe
  `.base/work/.ids/` reservations, advisory `.base/.lock` locking, and CRLF-canonical drift hashing.
- Restructured documentation suite (`README.md`, `docs/README.md`, `docs/SPEC.md`, `docs/CANON.md`,
  `docs/ADAPTERS.md`, `docs/UPGRADING.md`, `docs/DECISIONS.md`).

## [0.1.0] - 2026-07-16

### Added

- Initial walking skeleton: canonical definitions (`rules`, `agents`, `pipelines`, `knowledge`),
  `base init`, `base sync`, `base check`, `base work`, `base log`, and `base approve` stage-approval
  artifact gates.
