# Base operating-model core — architecture spec

**One sentence:** define a repository's AI **workflows, guardrails, proof, and outcomes** once in Git
and compile them natively to Claude Code, Codex, GitHub Copilot, Cursor, Gemini CLI, and Antigravity
without making Base an agent orchestrator.

Founding and amending decisions live in `DECISIONS.md`; this document specifies the `v3.0`
architecture contract.

## 1. Principles

1. **Git is the substrate.** Definitions, adopted packs, lockfiles, work, runs, evidence,
   attestations, and handoffs are plain files: diffable, cloneable, and harness-legible.
2. **One canon, native adapters.** Target output is compiled through a canonical capability IR,
   never independently authored. Native target asymmetries are reported rather than hidden behind a
   least-common-denominator claim.
3. **Base owns lifecycle and proof, not inference.** The CLI composes, validates, renders, gates,
   verifies, attests, and records. The host agent harness owns the model loop.
4. **Evidence has types and trust classes.** `fail` and `inconclusive` are distinct non-passing
   outcomes, and `self_asserted`, `issuer_observed`, and `scm_attested` claims are never conflated.
5. **Reusable core, explicit project edge.** Versioned, optionally signed packs hold shared
   operating models; `.base/canon/` holds project-specific overrides and executable verification
   contracts.

## 2. Three pillars, composition, and flow

| Pillar | What it covers | Underlying Base primitives |
|---|---|---|
| **Workflows** | How agents work and carry context across sessions | agents, skills, pipelines, knowledge, multi-session work & handoff state |
| **Guardrails** | What agents must follow and cannot silently bypass | global & path-scoped rules, `[security]`, `[mcp]`, sandboxes, `[scm]` rulesets, lifecycle hooks, approval gates |
| **Proof** | Verifiable evidence of what ran and who approved it | verifiers, session flight recorder, signed approvals, in-toto/DSSE change receipts, population reconciliation |

```text
$BASE_HOME/canon/          .base/packs/<id>/          .base/canon/
personal seed library  ->  ordered vendored packs  -> project overlay (wins)
                                     |
                                     | .base/base.toml (intent v3) + .base/base.lock (hashes)
                                     | base check / base sync / base scm
                                     v
  Claude        Codex         Copilot       Cursor              Gemini CLI        Antigravity       Forge/SCM
  CLAUDE.md     AGENTS.md     .github/*     .cursor/rules/*     .gemini/agents/*  AGENTS.md         GitHub Rulesets
  .claude/*     .codex/*      .agents/*     .cursor/{agents,    .gemini/settings  .agents/hooks.json (export & check)
  .mcp.json                   .vscode/mcp   skills,hooks,mcp}   .agents/skills/*  .agents/skills/*
                                     |
                                     v
         .base/{state,work,runs,evidence,session.jsonl,history,knowledge} -> DSSE Proof Graph
```

Global-only definitions are library inputs, not reproducible project inputs, and never render.
Adopted packs are immutable repository inputs recorded by semantic version and SHA-256 in
`.base/base.lock` (with optional Ed25519 DSSE pack signature provenance). Packs load in config
order; later IDs win. The project overlay wins last.

Schema `version = 3` separates human-authored intent (`.base/base.toml`) from machine-owned pack
and generated hashes (`.base/base.lock`). Base `v2.0` continues to read legacy schema `version = 2`
repositories and upgrades them atomically via `base upgrade`.

## 3. Canon

Canon kinds are rules, agents, skills, pipeline stages, pipelines, lifecycle policies, verifier
suites, and knowledge. Markdown bodies carry authored reasoning; YAML frontmatter carries bounded
structure. Base interprets references and direct commands but does not implement pipeline branching
or a workflow language.

Rules may declare optional `paths:` globs for conditional path-scoped loading. Harnesses with
native path scoping (`claude`, `cursor`, `copilot`) emit dedicated scoped rule files and omit those
bodies from always-on root instructions; `base check` audits always-on context token budgets
against `[context].max-always-on-tokens`.

Skills retain their full directory tree. Agents reference skills and declare an access posture.
Pipeline stages may reference a stage-approval gate, verifier suite, assigned agent, and an
independent-review requirement. Every pipeline ends with `record`, preserving one ledger entry for
completed, aborted, and failed exits.

Policies have four lifecycle events (`session-start`, `pre-tool-use`, `post-tool-use`,
`session-end`) and three modes (`context`, `guard`, `observe`). Verifiers are sequential direct-argv
checks with bounded timeouts and `pass | fail | inconclusive` outcomes. Declarative `[mcp.<id>]`
server intent (environment variable names only, never literal secrets) and `[security.sandbox]`
postures live in `.base/base.toml`. Exact schemas are in `CANON.md`.

## 4. Adapters and capability IR

Adapters compile canon plus config through Base's canonical capability IR (`src/capability.rs`:
`fs.read`, `fs.write`, `shell.exec`, `git.push`, `mcp.call`, `net.fetch`, `web.search`). `sync`
computes all outputs, compares them with `.base/base.lock` (or inline `[generated]` in v2), refuses
hand-edited collisions unless `--force`, removes obsolete generated files, writes the new set, and
atomically updates hashes. Owned output paths must be normal repository-relative components;
symlink/reparse-point traversal is refused.

An allowlisted `.base/native/` mirror composes existing target-specific instruction and JSON
configuration into `CLAUDE.md`, `AGENTS.md`, `.github/copilot-instructions.md`,
`.cursor/rules/base.mdc`, `.claude/settings.json`, `.codex/hooks.json`, `.github/hooks/base.json`,
`.cursor/hooks.json`, `.gemini/settings.json`, and `.agents/hooks.json`.

Non-hook CLI commands take a shared or exclusive advisory file lock at `.base/.lock`. Global
bundled-pack refresh uses `$BASE_HOME/.lock`; adoption holds the project lock and a shared
global-library lock.

All six targets receive native lifecycle hooks for equivalent events plus Hook Protocol `2`'s
fail-open post-tool session flight recorder (`base __hook observe --target <target>`). Declarative
`[mcp]` compiles to `.mcp.json` (Claude), `.cursor/mcp.json` (Cursor), `.vscode/mcp.json`
(Copilot), `.gemini/settings.json` (`mcpServers`), and `.codex/config.toml` (`[mcp_servers]`).
`[security.sandbox]` compiles natively to `.claude/settings.json` (`sandbox`) and
`.codex/config.toml` (`sandbox_mode`). `[scm]` exports and drift-checks authoritative GitHub
Repository Rulesets via `base scm export` and `base scm check`. The current matrix is in
`ADAPTERS.md`.

## 5. State, sessions, and evidence

- `work/W-NNNN-slug/item.md` (`W-0001` through `W-9999`): fixed `todo | doing | review | done`
  workflow. `done` requires a human `pass | fail` verdict; checked criteria are evidence, not an
  inferred verdict. New items atomically create `work/.ids/W-NNNN`.
- `state/`: supports both the default slot (`state/current-work`, `state/active-run`,
  `state/handoff.md`) and parallel multi-worktree/multi-agent sessions under
  `state/sessions/<id>/` via `--session <ID>` or `BASE_SESSION`, inspectable via `base state list`.
- `runs/<slug>/`: one auditable attempt containing `approvals/`, `evidence/verifications/*.json`
  (plus companion `.dsse.json` in-toto statements), and Hook Protocol `2`'s secret-free
  `session.jsonl` flight-recorder log.
- `history.jsonl`: append-only one-line run summaries.
- `knowledge/`: project lessons; canon knowledge supplies durable operating guidance.

## 6. Gates, unified DSSE proof, and failure posture

Base v2 unifies verifier receipts, stage approvals, pack integrity, and change receipts onto
asymmetric **Ed25519 in-toto / DSSE** (`ed25519-dsse`) while preserving backward-compatible
verification of legacy RFC 2104 HMAC-SHA256 (`hmac-sha256`) artifacts:

- `base verify <suite> --run <slug> --sign` auto-detects Ed25519 keys (`--key-file` or
  `BASE_ATTEST_KEY`) to sign receipts with `ed25519-dsse` and emit companion in-toto statements
  (`https://base.dev/attestation/verifier/v2`), falling back to HMAC-SHA256 when a symmetric key is
  used. Both `BASE_SIGNING_KEY` and `BASE_ATTEST_KEY` are scrubbed from child processes.
- `base approve <run> <gate> --sign` binds `request-sha256`, verifier evidence, and `git-head`,
  emitting `ed25519-dsse` + companion in-toto statements (`https://base.dev/attestation/approval/v2`)
  or legacy HMAC-SHA256.
- `base attest create --run <slug>` automatically harvests latest verifier checks, recorded
  approvals, harness identity, and `session.jsonl` exhibit hash into an in-toto/DSSE change receipt.
- `[trust]` in `.base/base.toml` pins repository-trusted Ed25519 public keys (`trusted-keys`),
  minimum receipt tier (`require-tier`), `require-approval`, `require-verifier-signature`,
  `require-signed-packs`, and `allowed-pack-signers`, automatically honored by `base log --verify`,
  `base attest verify`, and `base adopt`.
- Packs may declare `capabilities` in `pack.md` (`hooks`, `verifiers`, `commands`, `network`) and
  ship detached Ed25519 DSSE signatures (`pack.dsse.json`) via `base pack sign`.
- Hooks run under Hook Protocol `2` (`pre-tool`, `policy`, `observe`, `trust-v2`), write-protecting
  `.base/base.toml`, `.base/base.lock`, `.base/packs/**`, `.base/native/**`, generated MCP/Codex
  configs, and harness hook/settings files. Authoritative branch protection belongs at the Git
  server and is exported/verified via `base scm export` and `base scm check`.

## 7. The CLI

Rust, single binary, twenty-three verbs. Every verb supports `--json`; mutations touch Base-owned files,
managed pack bytes, manifest-listed generated output, or explicitly requested key/receipt/ruleset
artifacts.

| Verb | Job |
|---|---|
| `base init [--global] [--project] [--packs-only] [--force]` | scaffold the global library or a schema v3 project (`.base/base.toml` + `.base/base.lock`) |
| `base start [--pack] [--no-pack] [--migrate-native] [--migrate] [--force]` | onboard a repository: scaffold, adopt a pack, optionally migrate definitions, validate, and sync |
| `base upgrade [--check] [--dry-run]` | migrate a legacy schema v2 repository atomically to schema v3 (`.base/base.toml` + `.base/base.lock`) |
| `base canon <new\|list\|export>` | scaffold a canon definition with valid frontmatter, list composed definitions by source tier, or export the composed set as deterministic JSON for runtime adapters |
| `base sync [--check] [--force] [--diff]` | compile workflows, guardrails, MCP, and sandboxes to active targets, check drift, or preview diffs |
| `base check [--simulate] [--expect]` | validate composition, audit context token budgets, report fidelity, or dry-run simulate a pre-tool call |
| `base observe <ingest\|report\|attribution\|prune>` | commit secret-free spooled telemetry (`ingest --since <date>`), render outcome metrics (`report --format text\|json\|html`), attribute rule cost against denials (`attribution --rule <id>`), or prune event partitions older than a cutoff (`prune --before <date> --dry-run`) |
| `base fleet <scan\|report\|remediate\|policy>` | read organization-wide posture (`scan`), render the change since the previous scan (`report`), plan/apply capped remediation (`remediate`), or check repos against a versioned org policy (`policy --check\|--rollout`) |
| `base registry <index\|publish>` | vendor a git-backed pack index and verify it offline (`index --from --verify`), or publish a sealed pack into the index and sign its exact bytes (`publish --pack <path> --key-file <path> --dry-run`) |
| `base run <start\|status\|resume\|abort>` | supervise a declared runner under a required budget cap and a risk-tiered start guard, report the latest run, resume an interrupted one with event deduplication, or abort an incomplete one |
| `base adopt [<pack>] [--upgrade] [--from] [--ref] [--check-updates] [--require-signed] [--public-key]` | vendor, verify pack capabilities & DSSE signatures, check updates, or safely upgrade a versioned pack |
| `base ingest <path> [--run] [--report] [--scaffold] [--baseline] [--fail-on-regression] [--min-score] [--fleet] [--remediate]` | audit a repository or multi-repo fleet into scorecards, lift canon definitions, diff regressions, or emit GitOps remediation plans |
| `base pack <new\|check\|sign\|seal>` | scaffold, validate capabilities/checksums/signatures, Ed25519 DSSE-sign, or seal a library pack |
| `base work <list\|new\|show\|move\|board>` | manage folder-backed work items, verifier-gated closures, and the kanban board |
| `base log [<slug>] [--export] [--verify] [--key-file] [--public-key] [--require-signed]` | inspect run history, export a SHA-256 compliance audit packet, or fail-closed verify unified DSSE & HMAC proofs |
| `base approve [--deny] [--by] [--note] [--require-verifier] [--sign] [--key-file]` | write an evidence-bound, optionally Ed25519 DSSE or HMAC signed operator stage-gate verdict |
| `base verify <suite> [--run] [--sign] [--key-file]` | execute typed verifier checks, retain evidence, and sign receipts with Ed25519 DSSE or HMAC |
| `base state <show\|set\|clear\|context\|list> [--session]` | manage single or multi-worktree/session current work, active run bindings, and portable session context |
| `base doctor [--fix]` | diagnose Base installation, schema v3 lockfile readiness, sync drift, and hook readiness |
| `base completions <shell>` | generate shell completion scripts for bash, elvish, fish, powershell, or zsh |
| `base keygen [--out] [--label] [--force]` | generate an Ed25519 keypair for DSSE change receipts, verifier/approval signing, and pack signing |
| `base attest <create\|verify\|reconcile\|vectors>` | create (with `--run` auto-harvest), offline-verify, or single/fleet SCM-reconcile DSSE change receipts |
| `base scm <export\|check>` | export GitHub Repository Rulesets from `.base/base.toml` or drift-check live/snapshot branch protection |

`tests/spec.rs` tethers the visible verb set, documented flags, nested verb alternations, global
`--json` promise, and prose count to the clap definition.

## 8. v2.0 Stability & SemVer Compatibility Contract

Every `2.x` release (`requires-base = ">=2.0.0, <3.0.0"`) freezes these contracts for additive-only
evolution (breaking changes require `3.0.0`):

- **Schema `version = 3` + `.base/base.lock` (`version = 1`):** Clean separation of human-authored
  intent in `.base/base.toml` (`targets`, `gates`, `[security]`, `[trust]`, `[mcp]`, `[scm]`,
  `[context]`, `[[packs]]` declarations) from machine-owned hashes in `.base/base.lock`. Legacy
  schema `version = 2` repositories remain readable and upgradeable via `base upgrade`.
- **Canonical definitions & adapters:** All eight canon kinds (including path-scoped `paths:`
  rules), `.base/native/` overlays, capability IR, and six-target compilation surfaces preserve
  backward compatibility across `2.x`.
- **Hook protocol `2` & unified Ed25519 DSSE + legacy HMAC verification:** `base __hook capabilities`
  protocol `2` (`pre-tool`, `policy`, `observe`, `trust-v2`) remains backward-compatible with
  protocol `1` feature probes; Ed25519 DSSE (`in-toto` v1) is the primary asymmetric proof format
  alongside legacy `hmac-sha256` verification.
- **CLI & `--json` surface:** All nineteen documented verbs, subcommand alternations, and their
  top-level `--json` keys remain backward-compatible across `2.x`.

## 9. Non-goals

Model routing or headless agent dispatch · hosted coordination · accounts/auth · centralized policy
service · external tracker synchronization · secrets storage or distribution · hosted telemetry
aggregation · central package registry server · interpreting arbitrary workflow expressions.

## 10. Residual decisions

1. Pack publication remains Git/filesystem-native with detached Ed25519 DSSE signatures
   (`pack.dsse.json`); hosted registries remain deferred.
2. Remote harness-image bootstrap stays outside Base; teams install a `requires-base`-compatible
   binary where hooks execute.
3. Adapter surfaces are volatile. Each mapping carries an as-of date (`2026-12-02`) and must be
   re-verified before changing a target contract.
