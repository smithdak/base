# Result — Base v2.0.0 (`W-0049`)

## Outcome

Base `v2.0.0` unifies project messaging around **workflows, guardrails, and proof** (`D-043`) and
delivers the complete v2.0 platform architecture (`D-044`–`D-048`):

- **Schema `version = 3` & lockfile split (`D-044`):** `.base/base.toml` holds pure human intent
  (`version = 3`, `requires-base = ">=2.0.0, <3.0.0"`); machine-owned pack and generated-surface
  hashes live in `.base/base.lock` (`version = 1`). `base upgrade [--check] [--dry-run]` migrates
  legacy `version = 2` repositories deterministically.
- **Canonical Capability IR, scoped rules, context budgets, declarative MCP, and sandboxes (`D-045`):**
  `src/capability.rs` centralizes the cross-harness capability model (`FsRead`, `FsWrite`,
  `ShellExec`, `GitPush`, `McpCall`, `NetFetch`, `WebSearch`). Path-scoped rules (`paths:`
  frontmatter) compile natively to Claude, Cursor, and Copilot scoped instruction surfaces,
  `base check` reports always-on token budgets per target, `[mcp.<server>]` compiles declarative
  MCP configs (env-var names only), and `[security.sandbox]` compiles native sandbox profiles for
  Claude Code and Codex.
- **Hook Protocol `2` & multi-worktree/session state (`D-046`):** `base __hook capabilities`
  reports `protocol: 2` with `["pre-tool", "policy", "observe", "trust-v2"]`; fail-open
  `base __hook observe` logs secret-free session flight-recorder telemetry (`session.jsonl`);
  control-plane protection covers `.base/base.lock`, `.mcp.json`, `.cursor/mcp.json`,
  `.vscode/mcp.json`, and `.codex/config.toml`; `base state --session <id>` / `BASE_SESSION` /
  `base state list` / `base state set --run` isolate parallel agent sessions.
- **Unified asymmetric Ed25519 DSSE proof graph & signed packs (`D-047`):** `base verify --sign`,
  `base approve --sign`, `base attest create --run`, `base attest verify`, `base log --verify`,
  `base pack sign`, `base pack check`, and `base adopt --require-signed` share one Ed25519 DSSE
  (`in-toto` v1) trust model governed by `[trust]` while preserving legacy HMAC-SHA256 verification.
- **Forge/SCM governance, fleet reconciliation, fleet remediation, and `action.yml` v2 (`D-048`):**
  `[scm]` + `base scm export|check` compiles GitHub Repository Rulesets and drift-checks live or
  snapshot branch protection; `base attest reconcile --fleet` reconciles org-wide attestation
  coverage; `base ingest --fleet --remediate` outputs prioritized GitOps remediation plans;
  `action.yml` targets `v2.*` with DSSE, SCM, and schema-upgrade gates.

## Repository-Local Proof

- `base verify base --run 2026-12-02-base-v2-0-0`: `format`, `clippy`, `tests` (177 passed, 0 failed:
  74 unit + 102 CLI integration + 1 spec tether), and `generated-surfaces` all passed.
- `base verify delivery-foundation`: `canon` and `generated-surfaces` passed.
- Installed `base 2.0.0` dogfooded live on this repository: `base upgrade`, `base sync`, `base check`,
  `base upgrade --check`, `base doctor` (11 passed, 0 warnings, 0 failed), `base log --verify`
  (`posture: verified`), and `base ingest . --min-score 95` (`100/100`, Grade A).

## Residual Proof Gaps (Unavailable Locally)

- Remote GitHub Actions multi-OS CI matrix (`ubuntu-latest`, `macos-latest`, `windows-latest`),
  `cargo audit`, and release workflow packaging have not executed remotely yet until branch
  `feat/v2.0.0` is pushed and reviewed.
- Live GitHub Rulesets API reconciliation (`base scm check --repo owner/name`) requires a live
  remote repository with `gh` auth; offline `--snapshot` parity and ruleset export are unit- and
  integration-tested locally.
- Work item `W-0049` remains in `review` awaiting human `pass|fail` verdict before moving to `done`.
