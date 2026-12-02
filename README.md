# Base

**Define AI workflows, guardrails, proof, and outcomes once in Git. Compile natively to every coding harness. Verify in CI.**

[Quick start](#quick-start) · [How it works](#how-it-works) · [Commands](#commands) ·
[Project layout](#project-layout) · [Docs](#documentation)

## The problem

Every agent harness ships its own configuration format. Your rules get copy-pasted across
`CLAUDE.md`, `AGENTS.md`, and Copilot instructions — then drift apart. Nothing enforces your
process, no two tools behave the same, and every session starts from zero context.

Base fixes this. You define your repository's AI **workflows, guardrails, proof, and outcomes** once
in Git;
Base compiles them into each harness's native setup and verifies they were followed in CI — without
running an agent loop.

| Pillar | What it covers | Underlying primitives |
|---|---|---|
| **Workflows** | How agents work and carry context across sessions | agents, skills, pipelines, knowledge, work & handoff state |
| **Guardrails** | What agents must follow and cannot silently bypass | rules, `[security]`, sandbox & SCM rulesets, lifecycle hooks, approval gates |
| **Proof** | Verifiable evidence of what ran and who approved it | verifiers, runs, signed approvals, in-toto/DSSE change receipts |
| **Outcomes** | What the repository actually delivered, said honestly | observe telemetry, `base.metrics/v1`, fleet posture, supervised runs |

- **Author once, render everywhere** — one set of definitions, six native targets: Claude Code,
  Codex, GitHub Copilot, Cursor, Gemini CLI, and Antigravity.
- **Git is the database** — definitions, work items, runs, and evidence are reviewable files, not
  a hosted service.
- **Enforcement with honest outcomes** — gates, hooks, and verifiers report `pass`, `fail`, or
  `inconclusive`; a missing tool is never quietly treated as success.
- **Reusable starting points** — versioned, optionally signed packs you adopt by copy, including a
  bundled software-delivery operating model.
- **Outcomes without a server** — observe telemetry, fleet posture, and supervised runs stay in Git;
  every metric is receipt-bound or reports `missing_input`.

Base does not run an agent loop — your harness owns the model. Base is the CLI that composes,
validates, renders, gates, verifies, attests, and records.

## Quick start

Download a SHA-256-verified prebuilt binary via our 1-line installer, install with
[`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall), or build from source:

```console
# Option A: Homebrew (macOS / Linux)
brew install smithdak/tap/base

# Option B: Verified 1-line installer (Linux / macOS -> ~/.local/bin)
curl -fsSL https://raw.githubusercontent.com/smithdak/base/main/scripts/install.sh | sh

# Option C: Prebuilt binary via cargo-binstall (no Rust compilation required)
cargo binstall --git https://github.com/smithdak/base base-cli

# Option D: Build from source (requires Rust 1.93, pinned in rust-toolchain.toml)
cargo install --path .
```

```powershell
# Windows (Scoop)
scoop bucket add smithdak https://github.com/smithdak/homebrew-tap
scoop install smithdak/base

# Windows (PowerShell): SHA-256-verified installer into %USERPROFILE%\.local\bin
irm https://raw.githubusercontent.com/smithdak/base/main/scripts/install.ps1 | iex
```

See the **[Product Showcase & Live Scorecards](https://smithdak.github.io/base/)** or download archives with `SHA256SUMS.txt` from [GitHub Releases (`v2.0.0`)](https://github.com/smithdak/base/releases/tag/v2.0.0). Generate shell completions anytime with `base completions <bash|zsh|fish|powershell|elvish>`.

Then initialize any repository in one command:

```console
cd your-project
base start                    # one command: scaffold, adopt the delivery pack, validate, sync
```

`base start` creates `~/.base/` (your personal library), scaffolds `.base/` in the repository,
adopts the bundled `software-delivery` pack, validates everything, and generates:

| Harness | What Base writes |
|---|---|
| Claude Code | `CLAUDE.md`, `.claude/` |
| Codex | `AGENTS.md`, `.codex/`, `.agents/skills/` |
| GitHub Copilot | `.github/`, `.agents/skills/` |
| Cursor | `.cursor/` (`rules/base.mdc`, `agents/`, `skills/`, `hooks.json`) |
| Gemini CLI | `AGENTS.md` (via `.gemini/settings.json`), `.gemini/` (`agents/`, `settings.json`), `.agents/skills/` |
| Antigravity | `AGENTS.md` (shared advisory roles), `.agents/skills/`, `.agents/hooks.json` |

Then start a delivery pipeline from your harness:

| Harness | Invocation |
|---|---|
| Claude Code | `/delivery <task>` |
| Cursor | `/delivery <task>` |
| Antigravity | `/delivery <task>` |
| Codex | mention `$delivery <task>` |
| Copilot (CLI / cloud) | mention `$delivery <task>` |
| Copilot (VS Code) | run `.github/prompts/delivery.prompt.md` |
| Gemini CLI | activate agent skill `delivery` |

Rerunning `base start` is safe — it reports what changed instead of redoing work.

> [!TIP]
> Migrating an existing repo with `CLAUDE.md`, `.claude/`, `.cursor/`, `.codex/`, or `.agents/`?
> Use `base start --migrate` to lift portable custom agents, skills, rules, and `permissions.deny`
> rules into `.base/canon/` and `.base/base.toml`, preserve root configs in `.base/native/`, and
> archive lifted originals safely in `.base/native/migrated/`. (Or use `--migrate-native` for
> overlay-only composition.)

### Define your own system

Scaffold any building block with valid frontmatter, then compile it:

```console
base canon new rule no-secret-commits     # also: agent, skill, stage, pipeline,
                                          # policy, verifier, knowledge
base canon list                           # see everything composing today, by source
base check && base sync                   # validate and render to all harnesses
```

### Reference packs & auditing

Adopt versioned reference packs directly from [smithdak/base-packs](https://github.com/smithdak/base-packs)
or audit any existing repository without initializing Base first:

```console
# Adopt official AppSec, SOC2, PR, Incident, or Release packs from a pinned Git tag
base adopt security-review     --from https://github.com/smithdak/base-packs.git --ref v1.2.0
base adopt soc2-delivery       --from https://github.com/smithdak/base-packs.git --ref v1.2.0
base adopt pr-governance       --from https://github.com/smithdak/base-packs.git --ref v1.2.0
base adopt incident-response   --from https://github.com/smithdak/base-packs.git --ref v1.2.0
base adopt release-engineering --from https://github.com/smithdak/base-packs.git --ref v1.2.0
base adopt --check-updates
base check && base sync --diff && base sync

# Audit a single repository OR an entire folder of repos into an HTML scorecard
base ingest ./your-repo --report scorecard.html
base ingest ~/workspace --fleet --report fleet-scorecard.html

# Export or fail-closed verify a SHA-256 compliance audit packet (+ optional HMAC signatures)
base log --export audit-packet.html
base log --verify --require-signed
```

> [!IMPORTANT]
> Never edit managed pack bytes under `.base/packs/` or generated files like `CLAUDE.md` — change
> the source under `.base/canon/` and rerun `base sync`. Treat third-party packs as code: review
> their policy and verifier commands before adopting them.

### Enforce in GitHub Actions

Prevent configuration drift, enforce a minimum governance score, verify DSSE change receipts and SCM branch protection rulesets, and run the compliance audit gate on every pull request or release:

```yaml
- uses: smithdak/base@v2
  with:
    min-score: 80
    doctor: true
    upgrade-check: true
    scm-check: true
    verify-log: true
    require-signed: true
    public-key: ${{ vars.BASE_PUBLIC_KEY }}
    report-path: base-scorecard.html
    audit-packet-path: audit-packet.html
    comment-pr: true
```

See [`action.yml`](action.yml) for all inputs and outputs (`overall`, `grade`, `sprawl`, `portability`, `governance`, `report-path`, `audit-posture`, `root-digest`).

Upgrading from `v2.x` to `v3.0` (or `v1.x` to `v2.0`)? Follow [docs/UPGRADING.md](docs/UPGRADING.md)
or run `base upgrade`.

## How it works

Definitions compose in a fixed order — personal library first, then adopted packs, then the
project overlay wins last — and `base sync` renders them into each harness natively:

```mermaid
flowchart LR
  seed["personal library<br/>~/.base"]
  packs["adopted packs<br/>.base/packs"]
  overlay["project overlay<br/>.base/canon"]
  sync(["base sync"])
  claude["Claude Code<br/>CLAUDE.md · .claude/"]
  codex["Codex<br/>AGENTS.md · .codex/"]
  copilot["GitHub Copilot<br/>.github/ · .agents/skills/"]
  cursor["Cursor<br/>.cursor/"]
  gemini["Gemini CLI<br/>.gemini/ · AGENTS.md · .agents/skills/"]
  antigravity["Antigravity<br/>AGENTS.md · .agents/hooks.json · .agents/skills/"]
  seed --> sync
  packs --> sync
  overlay --> sync
  sync --> claude
  sync --> codex
  sync --> copilot
  sync --> cursor
  sync --> gemini
  sync --> antigravity
```

Where a target cannot express something natively, Base reports the reduced fidelity rather than
hiding it — the [adapter matrix](docs/ADAPTERS.md) says exactly what each harness gets.

Everything else accumulates as plain files under `.base/`: current work, handoffs between
sessions, run folders with retained evidence, and an append-only history ledger.

> [!NOTE]
> Hooks are workflow guardrails, not security boundaries. Protect your default branch at the Git
> server — that is the authoritative control.

## Commands

Twenty-three verbs, one binary. Every command accepts `--json`.

| Command | Job |
|---|---|
| `base start [--pack] [--no-pack] [--migrate-native] [--migrate] [--force]` | onboard a repo (and optionally migrate definitions + security rules) |
| `base init [--global\|--project] [--packs-only] [--force]` | scaffold the global library or a schema v3 project |
| `base upgrade [--check] [--dry-run] [--to 3\|4]` | migrate a legacy repo atomically to schema v3, or opt in to v4 tables |
| `base canon <new\|list> [--pack <id>]` | scaffold a definition; list what composes today |
| `base sync [--check] [--force] [--diff]` | compile workflows, guardrails, MCP, and sandboxes to active targets or preview diffs |
| `base check [--simulate] [--expect]` | validate composition, audit context token budgets, report fidelity, or dry-run simulate pre-tool calls |
| `base observe <ingest\|report\|attribution\|prune>` | commit secret-free spooled telemetry, render outcome metrics as text/JSON/HTML, attribute rule cost against denials, or prune old event partitions |
| `base fleet <scan\|report\|remediate\|policy>` | read organization posture, report the change since the previous scan, plan/apply capped remediation, or check repos against a versioned org policy |
| `base registry <index\|publish>` | vendor and verify the signed pack index offline, or publish a sealed pack and sign the index |
| `base run <start\|status\|resume\|abort>` | supervise a declared runner under a budget cap and risk guard, and resume interrupted runs |
| `base adopt [<pack>] [--upgrade] [--from] [--ref] [--check-updates] [--require-signed] [--public-key]` | vendor, verify pack capabilities & DSSE signatures, check updates, or upgrade a versioned pack |
| `base ingest <path> [--run] [--report] [--scaffold] [--baseline] [--fail-on-regression] [--min-score] [--fleet] [--remediate]` | audit a repo or org fleet, lift canon definitions, diff regressions, or emit GitOps remediation plans |
| `base pack <new\|check\|sign\|seal>` | scaffold, validate capabilities/checksums/signatures, Ed25519 DSSE-sign, or seal a library pack |
| `base work <list\|new\|show\|move\|board>` | manage work items (`--run`, `--require-verifier`, `--key-file` on `move`) and the kanban board |
| `base state <show\|set\|clear\|context\|list> [--session]` | manage single or multi-worktree/session current work, active run bindings, and session context |
| `base verify <suite> [--run] [--sign] [--key-file]` | run verifier checks, retain evidence, and sign receipts with Ed25519 DSSE or HMAC |
| `base approve <run> <gate> [--deny] [--by] [--note] [--require-verifier] [--sign] [--key-file]` | record an evidence-bound, optionally Ed25519 DSSE or HMAC signed operator gate verdict |
| `base log [<slug>] [--export] [--verify] [--key-file] [--public-key] [--require-signed]` | inspect run history, export an audit packet, or verify unified DSSE & HMAC proofs |
| `base keygen [--out] [--label] [--force]` | generate an Ed25519 keypair for DSSE change receipts, verifiers, approvals, and signed packs |
| `base attest <create\|verify\|reconcile\|vectors>` | create (with `--run` auto-harvest), offline-verify, or single/fleet SCM-reconcile DSSE receipts |
| `base scm <export\|check>` | export GitHub Repository Rulesets from `.base/base.toml` or drift-check branch protection |
| `base doctor [--fix]` | diagnose installation, schema v3 lockfile, sync drift, and hook readiness |
| `base completions <shell>` | generate shell completion scripts (`bash`, `elvish`, `fish`, `powershell`, `zsh`) |

`base sync --check` fails when any generated file is missing, stale, or hand-edited, so CI and
pre-push checks can catch drift. Verifier suites run commands with timeouts in an isolated process
group; their only verdicts are `pass`, `fail`, and `inconclusive`.

## Project layout

```text
~/.base/                     personal seed library
  canon/packs/<id>/          versioned pack library

<repo>/.base/
  base.toml                  human-authored intent (targets, gates, [security], [trust], [mcp], [scm], [context], packs)
  base.lock                  machine-owned SHA-256 lockfile (pack file hashes, pack signatures, generated manifest)
  packs/<id>/                immutable repository-vendored packs
  native/                    migrated harness-specific files (composed on sync; originals archived in migrated/)
  canon/                     project overlay — your definitions, wins last
    rules/                   global and path-scoped (`paths:`) project rules
    agents/                  roles and access posture
    skills/<id>/SKILL.md     Agent Skills plus resources
    pipelines/               staged workflows
    policies/                lifecycle hook contracts
    verifiers/               executable verification contracts
    knowledge/               project lessons
  state/                     current-work, active-run, handoff.md, and parallel sessions/<id>/
  work/                      work-item folders plus team ID reservations
  runs/                      run artifacts, verifier/approval DSSE receipts, and session.jsonl flight logs
  observe/                   spool, dated event partitions, rollups, prune receipts
  registry/                  vendored index, packs, and index.lock
  runners/                   base.runner/v1 descriptors
  run-tiers.toml             optional low/high risk globs for supervised runs
  history.jsonl              append-only run ledger
```

## Documentation

| Document | Answers |
|---|---|
| [docs/SPEC.md](docs/SPEC.md) | What is the shipped v3.0 architecture contract? |
| [docs/CANON.md](docs/CANON.md) | How do I author workflows, guardrails, and proof definitions? |
| [docs/RUN.md](docs/RUN.md) | How do runners, budgets, risk tiers, and resume work? |
| [docs/REGISTRY.md](docs/REGISTRY.md) | How do sealed packs and the offline registry work? |
| [docs/FLEET.md](docs/FLEET.md) | How does organization-wide posture scanning work? |
| [docs/ADAPTERS.md](docs/ADAPTERS.md) | What surface does each harness get, and where is fidelity reduced? |
| [docs/VERIFICATION.md](docs/VERIFICATION.md) | What is verified, how, and what remains unproven? |
| [docs/UPGRADING.md](docs/UPGRADING.md) | How do I upgrade to v3.0 (or from v1.x to v2.0)? |
| [docs/DECISIONS.md](docs/DECISIONS.md) | Why is Base built this way? |

Start at the [documentation index](docs/README.md) for a guided path.

## Development

This repository runs on its own operating model: `CLAUDE.md`, `AGENTS.md`, `.claude/`, `.codex/`,
`.github/`, `.cursor/`, `.gemini/`, and `.agents/` are **generated by `base sync`** — never edit them by hand.

```text
src/                    Rust CLI: twenty-three verbs (hand-edited)
tests/                  spec tether + CLI integration tests
docs/                   spec, canon contract, adapters, decisions
assets/packs/           bundled software-delivery pack installed by base init
.base/                  this repository's own Base project
```

Run the full proof before pushing:

```console
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
base sync --check
```
