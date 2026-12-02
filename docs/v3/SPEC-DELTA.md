# Base v3.0 — SPEC delta

**Status:** proposed target behavior, pending `G1`. This document amends
[`docs/SPEC.md`](../SPEC.md) for v3.0. `SPEC.md` continues to describe shipped behavior until
v3.0.0; at release this delta is merged into it and deleted.

Companion: [`CONTRACT.md`](CONTRACT.md) (frozen interfaces). Decisions: D-049–D-053.

---

## §1 Principles — two additions

6. **Outcomes are measured, not inferred.** A process claim without a measurement is a hypothesis.
   Base reports what the evidence supports and says `inconclusive` otherwise.
7. **Verification strength is a release gate.** Mutation, fuzzing, differential conformance, and
   benchmarks are part of the contract, not optional quality work.
8. **Metrics come from signed evidence.** An unsigned event may explain activity but can never move
   a delivery metric.

Unchanged: Git is the substrate; one canon, native adapters; Base owns lifecycle and proof, not
inference; typed evidence and trust classes; reusable core, explicit project edge.

## §2 Pillars and flow — a fourth pillar

| Pillar | What it covers | New in v3 |
|---|---|---|
| **Workflows** | agents, skills, pipelines, knowledge, session state | unchanged |
| **Guardrails** | rules, `[security]`, `[mcp]`, `[scm]`, hooks, gates | budget caps and risk tiers for `base run` |
| **Proof** | verifiers, receipts, attestations, reconciliation | run spend and runner identity bound into the receipt |
| **Outcomes** | verified-change rate, rework, gate attribution, cost, time-to-green | the v3 addition |

```text
$BASE_HOME/canon/  ->  .base/packs/  ->  .base/canon/
                              |
                              v
   Claude Codex Copilot Cursor Gemini Antigravity DSH(runtime)
                              |
                              v
   .base/{state,work,runs,history,session.jsonl,observe,fleet,registry}
                              |
                              v
        outcome metrics -> revised canon (the feedback loop)
```

## §3 Canon — no new kinds

v3 adds **no canon kind**. Rules, agents, skills, pipeline stages, pipelines, lifecycle policies,
verifier suites, and knowledge are unchanged; `paths:` scoping and token budgets stay as specified.
New surface: `base canon export --format json` exposes the composed set to `runtime` adapters
(schema `base.canon-export/v1`). Canon remains the single authored source.

## §4 Adapters — classes replace the flat matrix

The adapter matrix gains a **class** column: `render`, `hook`, `runtime` (CONTRACT §1). All six
existing targets are `render` + `hook`. DSH is the first `runtime` target: a plugin consumes
`base canon export --json` at execution time, with a rendered `AGENTS.md` fallback if the interface
is unavailable. Fidelity vocabulary is unchanged; every claimed surface must state a class and a
fidelity. Capability IR (`fs.read`, `fs.write`, `shell.exec`, `git.push`, `mcp.call`, `net.fetch`,
`web.search`) is unchanged and remains the only mapping layer.

Rule added: a target may not be added by hand-writing an adapter; it must pass the conformance
suite for its class.

## §5 State and evidence — three new stores

| Store | Path | Written by | Committable |
|---|---|---|---|
| Observe spool | `.base/observe/spool/<session>.jsonl` | hooks and runners | no |
| Observe events | `.base/observe/events/<date>.jsonl` | `observe ingest` only | yes (or git-ignored by policy) |
| Observe rollups | `.base/observe/rollups/<month>.json` | `observe ingest` | yes, deterministic |
| Fleet cache/snapshots | `.base/fleet/{cache.json,snapshots/}` | `fleet scan` | snapshots yes; cache no |
| Registry lock | `.base/registry/index.lock` | `registry index` | yes |
| Runner descriptors | `.base/runners/<name>.toml` | authored | yes |

Only `base observe ingest` promotes spooled events into the store; metric-bearing events
(`verifier.result`, `approval.decision`, `work.move`, `run.end`) must resolve a signed receipt or
are recorded as `self_asserted` and excluded from metrics.

Existing contracts are unchanged: work items, runs, approvals, verifier evidence, `history.jsonl`,
`session.jsonl`. `run.end` receipts now bind budget spend and runner identity.

## §6 Gates and failure posture — budget and risk tiers

- `base run` is a **supervisor**: it spawns a harness runner, enforces `[budget]` caps, applies
  gates, and records evidence. It never performs inference (amends D-006; see D-051).
- Risk tiers (`low | medium | high`) map paths to approval policy. Low-risk items may auto-approve a
  **stage gate** only when a verifier passes, no high-risk path is touched, and the policy hash is
  recorded. Auto-approval never satisfies a work-item `done` verdict — SPEC §5's human `pass | fail`
  requirement stands.
- The field-proven registry score is deferred to v3.1: it requires central aggregation, which
  conflicts with the no-required-server principle.
- A budget breach, stall, or kill always produces an `aborted` run with a receipt — never a silent
  stop.
- `fail` and `inconclusive` remain distinct. Outcome metrics inherit the same discipline.

## §7 CLI — 23 verbs

| Kind | Verbs |
|---|---|
| existing (19) | `start`, `init`, `upgrade`, `canon`, `sync`, `check`, `adopt`, `ingest`, `pack`, `work`, `state`, `verify`, `approve`, `log`, `keygen`, `attest`, `scm`, `doctor`, `completions` |
| new (4) | `observe`, `fleet`, `run`, `registry` |

`canon export` is a new subcommand, not a new verb. The full surface, flags, JSON keys, and exit
codes are frozen in CONTRACT §7.

## §8 Schema v4

`version = 4`, `requires-base = ">=3.0.0, <4.0.0"`, plus `[observe]`, `[fleet]`, `[run]`, `[budget]`,
`[registry]` (CONTRACT §6). The intent/lockfile split from schema v3 is preserved. Migration is
additive and atomic; `version = 2` and `version = 3` repositories remain readable.

## §9 Documentation set

New intent documents: `docs/v3/CONTRACT.md`, `docs/v3/SPEC-DELTA.md`, `docs/VERIFICATION.md`,
`docs/OBSERVE.md`, `docs/FLEET.md`, `docs/RUN.md`, `docs/REGISTRY.md`. `docs/ADAPTERS.md` gains the
class column and DSH. `docs/UPGRADING.md` gains the v3 path. Descriptive docs stay generated,
tethered, or deleted (D-016).
