# Base operating-model core — architecture spec

**One sentence:** define a repository operating model once—rules, agents, skills, pipelines,
policies, verifiers, knowledge, and state—and compile it to Claude Code, Codex, GitHub Copilot,
Cursor, Gemini CLI, and Antigravity without making Base an agent orchestrator.

Founding and amending decisions live in `DECISIONS.md`; this document specifies the shipped v1.0
General Availability contract.

## 1. Principles

1. **Git is the substrate.** Definitions, adopted packs, work, runs, evidence, and handoffs are
   plain files: diffable, cloneable, and harness-legible.
2. **One canon, native adapters.** Target output is compiled, never independently authored. Native
   target asymmetries are reported rather than hidden behind a least-common-denominator claim.
3. **Base owns lifecycle, not inference.** The CLI composes, validates, renders, gates, verifies,
   and records. The host agent harness owns the model loop.
4. **Evidence has types.** `fail` and `inconclusive` are distinct non-passing outcomes. A local pass
   cannot prove unavailable infrastructure or an external release gate.
5. **Reusable core, explicit project edge.** Versioned packs hold shared operating models;
   `.base/canon/` holds project-specific overrides and executable verification contracts.

## 2. Composition and flow

```text
$BASE_HOME/canon/          .base/packs/<id>/          .base/canon/
personal seed library  ->  ordered vendored packs  -> project overlay (wins)
                                     |
                                     | base check / base sync
                                     v
  Claude        Codex         Copilot       Cursor              Gemini CLI        Antigravity
  CLAUDE.md     AGENTS.md     .github/*     .cursor/rules/*     .gemini/agents/*  AGENTS.md
  .claude/*     .codex/*      .agents/*     .cursor/{agents,    .gemini/settings  .agents/hooks.json
                                            skills,hooks.json}  .agents/skills/*  .agents/skills/*
                                     |
                                     v
              .base/{state,work,runs,evidence,history,knowledge}
```

Global-only definitions are library inputs, not reproducible project inputs, and never render.
Adopted packs are immutable repository inputs recorded by semantic version and SHA-256. Packs load
in config order; later IDs win. The project overlay wins last.

The v0.2 contract requires `.base/base.toml` schema `version = 2`. Older v0.1 binaries reject it
before mutation instead of silently dropping `requires-base`, pack records, or generated surfaces.

## 3. Canon

Canon kinds are rules, agents, skills, pipeline stages, pipelines, lifecycle policies, verifier
suites, and knowledge. Markdown bodies carry authored reasoning; YAML frontmatter carries bounded
structure. Base interprets references and direct commands but does not implement pipeline branching
or a workflow language.

Skills retain their full directory tree. Agents reference skills and declare an access posture.
Pipeline stages may reference a stage-approval gate, verifier suite, assigned agent, and an
independent-review requirement. Every pipeline ends with `record`, preserving one ledger entry for
completed, aborted, and failed exits.

Policies have four lifecycle events (`session-start`, `pre-tool-use`, `post-tool-use`,
`session-end`) and three modes (`context`, `guard`, `observe`). Verifiers are sequential direct-argv
checks with bounded timeouts and `pass | fail | inconclusive` outcomes. Exact schemas are in
`CANON.md`.

## 4. Adapters

Adapters are pure functions of repository-resident canon plus config. `sync` computes all outputs,
compares them with the prior manifest, refuses hand-edited collisions unless `--force`, removes
obsolete generated files, writes the new set, and stamps hashes in `.base/base.toml`. Owned output
paths must be normal repository-relative components; symlink/reparse-point traversal is refused.

An allowlisted `.base/native/` mirror composes existing target-specific instruction and JSON
configuration into `CLAUDE.md`, `AGENTS.md`, `.github/copilot-instructions.md`,
`.cursor/rules/base.mdc`, `.claude/settings.json`, `.codex/hooks.json`, `.github/hooks/base.json`,
`.cursor/hooks.json`, `.gemini/settings.json`, and `.agents/hooks.json`. Markdown is appended; JSON
is recursively merged with native arrays (deduplicated) before Base arrays and Base winning scalar/type
conflicts. The committed overlay is input; the target file remains manifest-owned output.

Non-hook CLI commands take a shared or exclusive advisory file lock at `.base/.lock`; config,
pack, generated-surface, work, approval, and state mutations are exclusive. Reads/verifiers are
shared. Acquisition is bounded at 30 seconds, and `.base/.gitignore` excludes the lock file.
Global bundled-pack refresh uses `$BASE_HOME/.lock`; adoption holds the project lock and a shared
global-library lock. This prevents same-working-copy Base processes from losing config updates.

Claude Code, Codex, Copilot, Cursor, and Gemini CLI receive native custom agents, while Antigravity
receives advisory agent contracts in shared `AGENTS.md` to avoid global workspace plugin-name
collisions. Claude gets project skills under `.claude/skills`, Cursor gets project skills under
`.cursor/skills`, and Codex, Copilot, Gemini CLI, and Antigravity share open Agent Skills under
`.agents/skills`. All six targets receive native lifecycle hooks for equivalent events. Codex and
Antigravity `session-end` remain assisted, Codex project hooks require explicit trust, and Cursor
tool hooks cover shell execution (`beforeShellExecution`/`afterShellExecution`). Copilot pipelines
have separate CLI/cloud Agent Skill and VS Code prompt-file profiles. The current matrix and
verified-as-of references are in `ADAPTERS.md`.

## 5. State and evidence

- `work/W-NNNN-slug/item.md` (`W-0001` through `W-9999`): fixed
  `todo | doing | review | done` workflow. `done` requires a
  human `pass | fail` verdict; checked criteria are evidence, not an inferred verdict. New items
  atomically create `work/.ids/W-NNNN`; committing that reservation forces a Git integration
  conflict for independently allocated duplicate IDs. Duplicate metadata IDs and reservation
  mismatches fail `base check`.
- `state/current-work`: pointer to an existing work item. `state/handoff.md`: optional UTF-8 handoff
  with `work-item: W-NNNN` and `run: <slug>` frontmatter matching that pointer and an existing run,
  `# Handoff`, and a non-empty `## Next action`. Switching work rejects a stale handoff; clearing
  state removes both files.
- `runs/<slug>/`: one auditable attempt. `evidence/verifications/*.json`: verifier reports with
  stream hashes/counts by default and raw output only after per-check opt-in.
- `history.jsonl`: append-only one-line run summaries.
- `knowledge/`: project lessons; canon knowledge supplies durable operating guidance.

## 6. Gates and failure posture

Stage approval uses an operator-intended verdict artifact written with `base approve`. The command
requires the exact non-symlink `.request` file, binds `request-sha256` (and `git-head` when
available), validates one-line fields, and uses create-new reservation so concurrent deciders get one
CLI-level winner. Stage-approval gates may declare `require-verifier = "<suite>"` (or pass
`--require-verifier <suite>`) so approvals block unless the **latest** verifier report for
`<suite>` under `.base/runs/<slug>/evidence/verifications/` passed all checks (stale prior passes
after a newer failure are rejected; `--deny` remains allowed without passing verification). Approvers
may also pass `--sign [--key-file <PATH>]` (or set `BASE_SIGNING_KEY`) to attach a pure-Rust RFC 2104
HMAC-SHA256 signature over the canonical bound payload (and on `base verify --run --sign` to sign
verifier receipts with `base-verifier-v1` + monotonic sequence numbers), which `base log --verify [--key-file] [--require-signed]`
recomputes in constant time alongside request/evidence digest bindings, monotonic evidence ordering,
non-future receipt timestamps, cross-gate path matching, and
`.base/history.jsonl` validity. HMAC-SHA256 uses a shared symmetric secret between signer and CI
verifier: it detects post-signing tampering and proves secret possession, whereas asymmetric multi-party
non-repudiation stays outside this symmetric primitive. Hooks deny ordinary agent writes to
control-plane files, responded `.request` files, and
configured response paths, and deny covered mutation while a request lacks a response. Approval resumes
mechanically; denial is terminal for that plan, but routing it to `record aborted` remains
behavioral, so fidelity is `hybrid-hook`. While `by` stays operator-entered, `base work move <id> done --verdict pass --run <slug> --require-verifier <suite> [--key-file <PATH>]` likewise gates work closure on latest passing proof.

The built-in standing denial guards common direct default-branch writes through native pre-tool
hooks, with Codex rules as defense in depth. It recognizes ordinary/forced refspecs, `HEAD`/`@` on
the default branch, and GitHub MCP branch writes—including Copilot's sanitized
`github-mcp-server-*` tool namespace. Aliases, wrappers, hook disablement, and other host escape
paths remain possible; authoritative protection belongs at the Git server.

Canonical guard policies may opt into fail-closed behavior. Generated Codex/Copilot wrappers probe
Base hook protocol 1: built-in and fail-closed guards emit a native deny when Base is absent or
incompatible, while context/observe/fail-open policies skip. This makes compatible Base bootstrap a
mandatory prerequisite for mutation in those profiles. `base check` reports the runtime, profile,
scope, and trust prerequisites it can inspect; product-level timeouts can still be fail-open.
Policy commands and verifiers run in process groups/Windows Job Objects; timeouts and leader
completion terminate descendants while pipe handling stays deadline-bounded.

## 7. The CLI

Rust, single binary, seventeen verbs. Every verb supports `--json`; mutations touch Base-owned files,
managed pack bytes, manifest-listed generated output, or explicitly requested key/receipt artifacts.

| Verb | Job |
|---|---|
| `base init [--global] [--project] [--packs-only] [--force]` | scaffold the global library/project, or refresh only bundled packs |
| `base start [--pack] [--no-pack] [--migrate-native] [--migrate] [--force]` | onboard a repository: scaffold the library and project, adopt a pack, optionally migrate definitions, validate, and sync |
| `base canon <new\|list>` | scaffold a canon definition with valid frontmatter, or list composed definitions by source tier |
| `base sync [--check] [--force] [--diff]` | compile canon to active targets, check drift, or preview unified diffs without writing |
| `base check [--simulate] [--expect]` | validate composition, report gate/security fidelity, or dry-run simulate a pre-tool call |
| `base adopt [<pack>] [--upgrade] [--from] [--ref] [--check-updates]` | vendor, check upstream updates, or safely upgrade an immutable versioned pack from the global library, a local path, or a Git repository |
| `base ingest <path> [--run] [--report] [--scaffold] [--baseline] [--fail-on-regression] [--min-score] [--fleet]` | inverse-read one repository or a multi-repo fleet into portable inventory, scaffolded canon, governance scorecards, and baseline regression diffs |
| `base pack <new\|check>` | scaffold a library pack skeleton or validate a drafted pack before adoption |
| `base work <list\|new\|show\|move\|board>` | manage folder-backed work items, verifier-gated closures, and the kanban board |
| `base log [<slug>] [--export] [--verify] [--key-file] [--require-signed]` | inspect run history, export a SHA-256 compliance audit packet, or fail-closed verify bindings and HMAC signatures |
| `base approve [--deny] [--by] [--note] [--require-verifier] [--sign] [--key-file]` | write an evidence-bound, optionally HMAC-SHA256 signed operator stage-gate verdict |
| `base verify <suite> [--run] [--sign] [--key-file]` | execute typed verifier checks, optionally retain evidence, and sign receipts with HMAC-SHA256 |
| `base state <show\|set\|clear\|context>` | manage current work and emit portable session context |
| `base doctor [--fix]` | diagnose Base installation, project health, sync drift, and hook readiness |
| `base completions <shell>` | generate shell completion scripts for bash, elvish, fish, powershell, or zsh |
| `base keygen [--out] [--label] [--force]` | generate an Ed25519 keypair for asymmetric DSSE change receipts |
| `base attest <create\|verify\|reconcile\|vectors>` | create, offline-verify, or SCM-reconcile zero-config DSSE agent-change receipts |

`tests/spec.rs` tethers the visible verb set, documented flags, nested verb alternations, global
`--json` promise, and prose count to the clap definition.

## 8. v1.0 Stability & SemVer Compatibility Contract

Every `1.x` release (`requires-base = ">=1.0.0, <2.0.0"`) freezes these contracts for additive-only
evolution (breaking changes require `2.0.0`):

- **Repository schema (`version = 2`):** Older `0.2`–`0.9` `.base/base.toml` configs (with optional
  `requires-base`, `[security]`, `[[gates]].require-verifier`, and `[[packs]].source`/`ref`) remain
  valid inputs across all `1.x` releases; new fields stay strictly optional with safe defaults.
- **Canonical definitions & adapters:** All eight canon kinds, frontmatter schemas, `.base/native/`
  overlays, and six-target compilation surfaces (`claude`, `codex`, `copilot`, `cursor`, `gemini`,
  `antigravity`) preserve backward compatibility across `1.x`.
- **Hook protocol `1` & HMAC-SHA256 v1 signatures:** `base __hook capabilities` protocol `1`
  (`pre-tool`, `policy`), fail-closed guardrail semantics, and the `signature-alg: hmac-sha256` v1
  approval signing payload remain stable across `1.x`.
- **CLI & `--json` surface:** All fifteen documented verbs, subcommand alternations, and their
  top-level `--json` keys remain backward-compatible across `1.x`.

Shipped capabilities guaranteed in `v1.0.0`:

1. Versioned packs (local, global library, and pinned remote Git repos via `base adopt --from --ref`,
   plus recorded provenance and non-mutating `base adopt --check-updates`) compose with
   deterministic precedence, SHA-256 verification, and safe upgrades.
2. Rules, agents, skills plus resources, pipelines, policies, verifiers, and knowledge compile across
   all six active targets (`claude`, `codex`, `copilot`, `cursor`, `gemini`, `antigravity`) with honest
   fidelity, scope, and prerequisite reporting, plus non-mutating `base sync --diff` previews and
   `base completions` shell scripts.
3. Declarative `[security]` policies (`protected-paths`, `deny-read-paths`, `deny-commands`, and
   `security.mcp.<server>`) enforce fail-closed pre-tool guardrails across harness hooks with
   defense-in-depth rules and verifiable `base check --simulate [--expect]` dry-run simulation.
4. `base ingest --scaffold` and `base start --migrate` lift portable custom agents, skills, rules, and
   `permissions.deny` rules cleanly into `.base/canon/` and `.base/base.toml` while archiving originals
   into `.base/native/migrated/`.
5. `base ingest` audits single repositories and multi-repo `--fleet` trees zero-setup into HTML,
   Markdown, and JSON scorecards, supports `--baseline` / `--fail-on-regression` diffing in CI and
   `action.yml`, and `base doctor [--fix]` verifies installation and repository health cleanly.
6. Evidence-gated stage approvals (`require-verifier`), verifier-gated work closures (`base work move --run --require-verifier`), content-bound & HMAC-SHA256 signed approval artifacts (`base approve --sign`), `base log --verify [--require-signed]`, and `action.yml` release-gate outputs provide verifiable cross-session delivery proof.
7. Generated UTF-8 drift is invariant to Git CRLF checkout conversion; non-UTF-8 resources remain
   byte-exact.
8. Format, clippy, cross-platform tests (Linux, macOS, Windows), generated drift checks, v1.0 contract
   compatibility tests, and the spec tether pass in Base CI.

## 9. Non-goals

Model routing or headless agent dispatch · hosted coordination · accounts/auth · centralized policy
service · external tracker synchronization · secrets distribution · telemetry aggregation ·
marketplace/registry protocol · interpreting arbitrary workflow expressions.

## 10. Residual decisions

1. Pack publication remains a Git/filesystem concern; signed central registries remain deferred until
   enterprise teams demonstrate a bottleneck.
2. Remote harness-image bootstrap stays outside Base; teams install a `requires-base`-compatible
   binary (via Homebrew, Scoop, WinGet, `install.sh` / `install.ps1`, `cargo-binstall`, or GitHub
   Releases) where hooks execute.
3. Adapter surfaces are volatile. Each mapping carries an as-of date (`2026-11-29`) and must be
   re-verified before changing a target contract.
