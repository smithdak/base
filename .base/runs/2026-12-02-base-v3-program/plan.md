# Plan — Base v3.0: The Delivery Control Plane

- **Status:** proposed — awaiting `plan-approval` gate (`G0`)
- **Author:** lead (DSH) · **Date:** 2026-12-02
- **Baseline:** `main` @ `17d68aa` · Base `2.0.0` · 177 tests · 48 decisions · 49 work items
- **Program run:** `.base/runs/2026-12-02-base-v3-program/`

---

## 0. Executive summary

Base v2.0 answers *"did the agent follow the process?"* v3.0 answers *"did the process work, what
did it cost, and is it getting better?"*

v3.0 adds a fourth pillar — **Outcomes** — on top of Workflows, Guardrails, and Proof, and ships
four product surfaces that turn Base from a per-repo compiler into a delivery control plane:

| Surface | Verb | Question it answers |
|---|---|---|
| **Observe** | `base observe` | What did our agents do, what did it cost, and did it work? |
| **Fleet** | `base fleet` | Is every repo in the org governed, drifting, or exposed? |
| **Run** | `base run` | Can a work item be delivered end-to-end under policy, budget, and evidence? |
| **Registry** | `base registry` | Are the operating models we adopt signed, compatible, and proven? |

Delivered by a swarm of nine roles in six squads over four phases, under a frozen interface
contract, on an integration branch, with independent verification and a standing red team.

**Plan at a glance**

| | |
|---|---|
| Work items | 36 active (`W-0050`–`W-0085`) across 6 epics |
| Calendar | 6.5 weeks of agent time at 6–10 concurrent agents |
| Budget | **$750–900** ceiling; base estimate $610–800 |
| Human gates | 6 (`G0` plan, `G1` contract, `G2` observe, `G3` fleet, `G4` runtime, `G5` release) |
| Release | Base `3.0.0`, schema v4, 7 targets, action `@v3` |
| Proof | Every item: evidence + independent reviewer verdict. Program: one DSSE attestation. |

---

## 1. Mission and thesis

**Mission.** Make Base the system of record for *how AI agents deliver software* — define the
operating model once, prove it ran on every change, and let the evidence improve the model.

**Thesis.** The rate of autonomous improvement is bounded by the strength of the verifier and the
quality of the feedback. Base already has an unusually strong verifier (`base verify base`, spec
tether, drift checks) and an inert feedback channel (`session.jsonl` from Hook Protocol 2). The
highest-leverage dollar is the one that closes that loop. Breadth without feedback produces a
beautiful, over-engineered CLI; feedback produces a product.

**What the money buys.** Roughly 36 work items of the size that took Base from `0.1` to `2.0` —
another full major version plus an ecosystem — provided the work is aimed at the loops that
compound. This plan aims it there and refuses the two traps: adapter breadth for its own sake, and
governance theater that measures hygiene instead of outcomes.

---

## 2. Scope: what v3.0 is, and is not

### In scope

1. **Outcome telemetry** — event schema, local store, metrics engine, attribution, outcome
   scorecard. Secrets never recorded; content never recorded.
2. **Fleet control plane** — org enumeration, incremental scan, trend dashboard, dry-run-first
   remediation campaigns, org policy packs, GitHub App packaging. Self-hosted; no required service.
3. **Supervised runtime** — harness-agnostic runner protocol, `base run`, budget enforcement,
   risk-tiered approval, crash-safe resume. Base supervises; it never owns inference.
4. **Signed pack registry** — manifest v2, git-backed index, publish/verify, field-proven score.
5. **Platform hardening** — DSH as the seventh target (runtime adapter class), hook fuzzing,
   mutation testing, adapter conformance fixtures, schema v4, scale benchmarks.
6. **Release engineering** — docs, website, migration guide, packaging, provenance, action `@v3`.

### Out of scope (explicitly deferred)

- Model hosting, prompt routing, or an agent IDE.
- A required SaaS database. Any hosted dashboard is a read-only projection of git artifacts.
- Cloud-hosted execution of customer code (v3 runs on your machine / your CI).
- Marketplace payments or billing.
- Rewriting the six existing adapters. They are extended, not replaced.

### Hard constraints

| Constraint | Why | Enforcement |
|---|---|---|
| Git is the substrate | portability, audit, review | every artifact is a reviewed file |
| No required server | trust, offline, enterprise | `base doctor` fails if fleet/run require a service |
| Harness owns the model | D-006, neutrality | `base run` spawns harnesses; no inference code |
| Backwards compatible | existing users | v2→v3 upgrade fixtures in CI |
| Honest evidence | credibility | `pass \| fail \| inconclusive`; never inferred |
| Every item evidenced | anti-theater | no merge without a run folder + reviewer verdict |

---

## 3. Success criteria (G5 release gates)

v3.0 ships only when every row is green and re-runnable from a clean clone.

| # | Criterion | Threshold | Proof artifact |
|---|---|---|---|
| S1 | Observe accuracy | 5 outcome metrics over this repo's historical corpus + 3 synthetic fixture repos; human agreement ≥ 90% on a 20-change sample (repository-local proof) | `.base/runs/<slug>/evidence/observe-agreement.md` |
| S2 | Cost attribution | tokens and USD per shipped change, marked `inconclusive` where the harness gives no data | `base observe report --json` |
| S3 | Fleet scale | 100-repo scan ≤ 10 min; incremental ≤ 60 s; zero writes outside dry-run | benchmark run + signed report |
| S4 | Fleet safety | remediation opens PRs only with scoped token, cap, and receipt; default is plan mode | sandbox-org transcript |
| S5 | Runtime proof | one real work item delivered end-to-end on DSH: plan → gate → implement → verify → attest, budget respected, ≤ 1 human intervention | run folder + verifiable DSSE receipt |
| S6 | Registry | 10 signed packs; offline index verification; adoption ≤ 2 min | `base registry index --verify` |
| S7 | Verification strength | mutation ≥ 80% on 4 core modules; 100k fuzz execs, zero crashes; 7 conformance fixtures | CI jobs + corpus |
| S8 | Compatibility | v2.0 repo upgrades with no manual edits; all 177 legacy tests pass | upgrade fixtures + CI |
| S9 | Docs | drift check green; no shipped verb undocumented in SPEC | `base sync --check` + doc test |
| S10 | Security | no open P0/P1 from the Phase 4 adversarial audit | audit report + dispositions |

> [!IMPORTANT]
> With no external fleet available at G0, S1 is proven **repository-locally**: this repo's 20
> historical runs plus three synthetic fixture repos generated from real harness payloads. That is
> repository-local proof, not production proof, and it is labelled as such everywhere it appears.
> The adoption campaign in `W-0085` closes the gap after release; until then, outcome metrics ship
> advisory and never gate a release.

---

## 4. Surface delta

### New and extended verbs

```console
# Outcomes
base observe ingest [--since <date>] [--json]        # fold session.jsonl + runs + receipts into events
base observe report [--format text|json|html] [--since] [--repo]
base observe attribution [--rule <id>] [--json]      # which rules/skills fired, what they cost

# Fleet
base fleet scan --org <org> [--incremental] [--offline <dir>] [--json]
base fleet report [--format html|json] [--out <path>]
base fleet remediate [--plan|--apply] [--max-prs <n>] [--dry-run]
base fleet policy [--check|--rollout] [--pack <id>]

# Runtime
base run start <work-item> --runner <name> [--budget <usd>] [--dry-run]
base run status [<run>] [--json]
base run resume <run>
base run abort <run> [--reason]

# Registry
base registry index [--from <git-url>] [--verify] [--json]
base registry publish --pack <id> [--key-file <path>] [--dry-run]
```

### Extended

- `base doctor` — observe store health, fleet token scopes, runner availability, budget config.
- `base check` — validates `[observe]`, `[fleet]`, `[run]`, `[budget]`, `[registry]` sections and
  fails closed on unknown fields.
- `base log --export` — outcome packet alongside the existing compliance packet.
- `base ingest` — emits observe events for audited repos; scorecard gains outcome dimensions.
- `action.yml` — `fleet-check`, `observe-report`, `run-budget` inputs; `@v3`.
- Scorecard — conformance **and** outcome dimensions, with explicit `inconclusive` cells.

### Messaging

Four pillars: **Workflows · Guardrails · Proof · Outcomes**. The first three are unchanged; Outcomes
is the v3 addition and the reason to upgrade.

---

## 5. Architecture delta

### 5.1 Modules

```text
src/
  observe/
    event.rs        # base.event/v1 envelope + typed payloads
    store.rs        # append-only JSONL + deterministic daily rollups
    redact.rs       # secret-free guarantees, path/content policy
    metrics.rs      # verified-change, rework, gate attribution, cost, time-to-green
    attribution.rs  # rule/skill firing + context-token ROI
  fleet/
    model.rs        # org → repos → posture snapshot
    transport.rs    # GitHub via `gh` CLI when present, else token + minimal HTTP
    scan.rs         # incremental cache, offline directory mode
    report.rs       # self-contained HTML + JSON
    remediate.rs    # plan → PR campaign, scoped, capped, receipted
    policy.rs       # org policy pack compare/rollout
  run/
    protocol.rs     # base.runner/v1 descriptor + NDJSON event contract
    supervisor.rs   # spawn, stream, gate, budget, kill, resume
    budget.rs       # USD/token/wall caps, burn meter, abort receipt
    risk.rs         # path → risk tier → approval policy
  registry/
    manifest.rs     # pack.md v2
    index.rs        # git-backed index, offline verify
    publish.rs      # sign + PR to index
    score.rs        # opt-in field rollups, k-anonymity
  config/
    mod.rs          # section registry (split for parallel ownership)
    observe.rs fleet.rs run.rs registry.rs   # per-squad section files
```

### 5.2 Storage — Git-native, no new database

- `.base/observe/events/YYYY-MM-DD.jsonl` — append-only, secret-free, content-free.
- `.base/observe/rollups/YYYY-MM.json` — deterministic aggregates, committed.
- `.base/fleet/cache.json`, `.base/fleet/snapshots/<ts>.json` — incremental scan + trend history.
- `.base/registry/index.lock` — pinned index commit + signature.
- No SQLite, no daemon state, no hidden directory outside `.base/`.

Rationale: a single binary, offline operation, reviewable diffs, and no C dependency. Scale is
handled by rollups and streaming scans, not by an embedded DB (proven at 1M events in `W-0080`).

### 5.3 Contracts introduced in Phase 0 (frozen at G1)

| Contract | Shape | Owner |
|---|---|---|
| `base.event/v1` | envelope `{schema,id,ts,type,session,run,work_item,harness,attrs}`; types `session.tool`, `run.start`, `run.end`, `verifier.result`, `approval`, `work.move`, `cost.tick` | Architect |
| `base.metrics/v1` | named metrics with unit, window, formula id, `status: ok\|inconclusive` | Observe |
| `base.runner/v1` | `[run.runners.<name>]` authoritative, `.base/runners/<name>.toml` identical; `{command, args, cwd, env(names), event-source, event-file, heartbeat-seconds, capabilities}`; NDJSON events; mapped exit codes | Runtime |
| `base.registry/v1` | `pack.md` v2 frontmatter: `schema`, `requires-base`, `capabilities`, `dependencies`, `provenance`, `checksum` | Registry |
| Adapter class | `render` (static output) · `hook` (lifecycle binding) · `runtime` (harness executes Base directly) | Architect |
| Config v4 | `[observe] [fleet] [run] [budget] [registry]`, unknown fields rejected | Architect |

### 5.4 Schema v4

Additive, optional, never required to boot:

```toml
version = 4
requires-base = ">=3.0.0, <4.0.0"

[observe]
enabled = true
retention-days = 90
redact-paths = [".env", "**/*.pem"]
[observe.pricing]            # user-supplied; never hardcoded
"claude-opus" = { input-per-mtok = 15, output-per-mtok = 75 }

[fleet]
orgs = ["acme"]
cache-ttl-minutes = 60
read-only = true

[run]
default-runner = "dsh"
max-budget-usd = 25
risk-tiers = { low = ["docs/**", "tests/**"], high = ["src/security/**", ".github/**"] }

[registry]
index = "https://github.com/smithdak/base-packs"
require-signed = true
```

Migration: `base upgrade --to 4` writes only defaults the user did not set, is idempotent, and
keeps `version = 3` repositories fully readable. New features degrade to `inconclusive` or refuse
with an explicit upgrade instruction — never silently.

### 5.5 Adapter taxonomy (why DSH is not another render target)

v2 adapters are `render` (compile to files) plus `hook` (lifecycle callback). DSH can execute code
and read canon at runtime, so it ships as the first **`runtime`** adapter: a thin DSH plugin that
calls `base canon export --json` and projects agents, skills, pipelines, and gates directly, with a
rendered `AGENTS.md` fallback. That removes drift for that target and proves the capability IR is
not a rendering detour.

**Rule, enforced at G1:** no eighth adapter may be hand-written. Adding a target requires either a
declared `runtime` surface or a conformance-probed `render`/`hook` surface. This is the guard
against the adapter treadmill consuming the program budget.

### 5.6 Security posture

- Observe events never contain file contents, prompts, responses, command output, or secrets.
  `redact.rs` is verified by a secret-corpus test and a red-team pass.
- Fleet tokens are read from `GH_TOKEN`/`GITHUB_TOKEN`; never written to disk or receipts.
- Remediation is plan-first; `--apply` requires an explicit flag, a cap, and produces a receipt.
- `base run` enforces a hard budget cap, a kill switch, and the existing default-branch guard.
- Registry trust reuses `[trust]` (`trusted-keys`, `require-signed-packs`, `allowed-pack-signers`).

---

## 6. Decisions to ratify (proposed)

| ID | Decision | Consequence |
|---|---|---|
| **D-049** | Outcomes become the fourth pillar; telemetry is first-class and git-native. | Scorecard changes meaning; v3 messaging; observe becomes a release gate. |
| **D-050** | The fleet control plane is optional, self-hosted, and git-backed. A hosted view is a read-only projection, never the source of truth. | Preserves no-vendor-lock-in; enterprise deploys behind their own GitHub. |
| **D-051** | Supervisor mode amends D-006: Base may supervise a delivery loop it does not own; inference stays with the harness. | `base run` is in scope; guardrails and budget become runtime controls. |
| **D-052** | Schema v4 and the adapter-class taxonomy (`render`/`hook`/`runtime`). | Additive migration; DSH as first runtime target; explicit rule against hand-written adapters. |
| **D-053** | Verification-first release gates: mutation, fuzzing, differential conformance, and benchmarks are required at G5, not optional. | Raises cost per item; raises the ceiling on everything agents can safely change. |
| **D-054** | Contract revision 2 after independent review: test commitment, `requires-base` rewrite, event authenticity, registry anti-rollback, unified runner descriptor, JCS ids, field score deferred. | Frozen contract at G1 reflects the review; the field-proven score leaves v3.0 (no item ID). |

Alternatives considered and rejected: a hosted SaaS control plane (breaks portability and trust);
SQLite event store (dependency + opaque diffs); eighth and ninth render adapters (maintenance
treadmill); keeping outcomes as a report-only feature (leaves the feedback loop open).

---

## 7. The swarm

### 7.1 Topology

| Role | Count | Owns | Writes code |
|---|---|---|---|
| **Lead** (root) | 1 | plan, sequencing, contracts, merges, gates, human interface, release | integration only |
| **Architect** | 1 | SPEC, DECISIONS, schema, CLI surface, config registry, adapter taxonomy | contract files |
| **Verification engineer** | 1 | mutation, fuzz, conformance fixtures, benchmarks, independent test design | `tests/`, `fuzz/` |
| **Observe squad** | 2 | implementer + independent reviewer | `src/observe/**` |
| **Fleet squad** | 2 | implementer + independent reviewer | `src/fleet/**` |
| **Registry squad** | 2 | implementer + independent reviewer | `src/registry/**` |
| **Runtime squad** | 2 | implementer + independent reviewer | `src/run/**` |
| **Platform squad** | 2 | implementer + reviewer; adapters, hooks, config split | `src/render.rs`, `src/capability.rs`, `src/commands/hook.rs` |
| **Red team** | 1 | bypass corpus, adversarial audit, reward-hacking detection | `tests/adversarial/**` |
| **Docs/release** | 1 | docs, website, changelog, packaging, provenance | `docs/`, `website/` |
| **Product skeptic** | 0.5 | scope challenge, over-engineering review, external-feedback quota | none (verdicts only) |

Peak concurrency: 8. Sustained: 5–6. Phase 0 runs lean (4) because the contract must be right
before anyone fans out.

### 7.2 Operating protocol

1. **Worktree per squad.** `git worktree add ../v3-<squad> -b feat/v3-<squad> v3`. Squads never
   share a working tree. The lead's tree stays clean for merges.
2. **Session isolation.** Every agent exports `BASE_SESSION=v3-<squad>` and binds `base state set`.
   `base state list` is the live roster of who is working on what.
3. **Claim before code.** `base work move <id> doing` before the first edit. The board — not chat —
   is the source of truth for status. Two agents may never hold the same item.
4. **Ownership map.** Single writer per path glob (Appendix A). Shared files are owned by the
   architect or lead; squads submit contract changes as ADRs, never edits.
5. **Contract freeze at G1.** Any change to `base.event/v1`, `base.metrics/v1`,
   `base.runner/v1`, `base.registry/v1`, config v4, or the CLI surface requires an ADR plus lead
   sign-off. Contract changes are the most expensive thing in the program; price them accordingly.
6. **Integration branch, not main.** Squads merge `feat/v3-*` into `v3` only when
   `base verify base` and `base sync --check` are green. The lead merges; `main` is untouched until
   `G5`.
7. **Evidence, not claims.** Every item produces `plan.md`, `evidence/`, a reviewer verdict, and
   `result.md` under `.base/runs/<slug>/`. A self-merge is a process violation.
8. **Independent verification.** The reviewer for an item is never its author and writes its checks
   from the contract, not the implementation. The verification engineer may veto any merge whose
   tests do not bite (mutation check).
9. **Communication.** Squads report to the lead; the lead broadcasts. Decisions land in
   `docs/DECISIONS.md`; lessons land in `.base/canon/knowledge/v3-<squad>.md`; nothing durable lives
   only in a conversation.
10. **48-hour rule.** If an agent is blocked for more than 48 agent-hours, it writes a durable
    handoff and escalates. No silent stalls, no heroics.

### 7.3 DSH orchestration mechanics

- **Persistent squads** are subagents with their own worktrees, messaged through `send_message`.
  They keep context across items within a phase.
- **`workflow` fan-out** handles the embarrassingly parallel work: auditing all seven adapter
  surfaces, reviewing 36 item outcomes for evidence, sweeping docs for drift, triaging red-team
  findings, and generating migration fixtures. Fan out, then aggregate.
- **Parallel independent verification**: every item gets a second agent that did not write it, run
  as a separate workflow stage so the reviewer cannot see the author's reasoning.
- **Budget control**: the lead tracks spend per phase; from `G2` onward the program measures its own
  cost with `base observe` (dogfooding as instrumentation).
- **Continuity**: the plan, board, decisions, and handoffs are the memory. Any agent can be replaced
  mid-phase without losing the program.

### 7.4 Anti-failure controls

| Failure mode | Control |
|---|---|
| Duplicate work | board claim + lead assignment; no item twice |
| Merge conflict storms | ownership map, section-split config, small merges every 48h |
| Contract drift | freeze at G1; ADR-only changes; spec tether test |
| Reward hacking | independent reviewer, mutation score, red team, `inconclusive` discipline |
| Over-engineering | product skeptic review; no new dependency without ADR; synthetic scenario suite + dogfood quota |
| Context loss | decisions + handoff + squad knowledge files |
| Scope creep | fixed phase exit criteria; a written defer list per phase |
| Adapter treadmill | one-target-per-phase cap; runtime-class rule; kill criterion R1 |
| Telemetry theater | human-agreement check (S1); `inconclusive` over invented values |

---

## 8. Work breakdown

### 8.1 Epics

| Epic | Name | Phase | Items | Outcome |
|---|---|---|---|---|
| **E0** | Foundation & verification uplift | 0 | 7 | contract, fuzzing, mutation, fixtures, DSH target |
| **E1** | Observe | 1 | 7 | outcome metrics an operator trusts |
| **E2** | Fleet | 2a | 6 | org-scale posture and remediation |
| **E3** | Registry | 2b | 4 | signed, discoverable packs |
| **E4** | Run | 3 | 6 | supervised delivery with budget + evidence |
| **E5** | Harden & release | 4 | 6 | v3.0.0, audited, documented, shipped |

### 8.2 Items

| ID | Item | Squad | Depends on | Phase |
|---|---|---|---|---|
| W-0050 | Program charter, board, worktrees, sessions | Lead | — | 0 |
| W-0051 | Baseline close-out: W-0049 verdict, `v3` integration branch, timing baseline | Lead | — | 0 |
| W-0052 | Verification uplift I: mutation testing + coverage gates on 4 core modules | Verification | — | 0 |
| W-0053 | Verification uplift II: fuzz targets for `__hook pre-tool`/`observe` + bypass corpus | Verification / Red team | — | 0 |
| W-0054 | Adapter conformance fixtures for 7 targets (golden render + hook payloads) | Verification / Platform | — | 0 |
| W-0055 | v3 contract: SPEC delta, schema v4, CLI surface, event/metrics/runner/registry schemas, config section split | Architect | — | 0 |
| W-0056 | DSH adapter as first `runtime` target (plugin + `AGENTS.md` fallback) | Platform | W-0055 | 0 |
| W-0057 | Event store + redaction (`base observe ingest`) | Observe | W-0055 | 1 |
| W-0058 | Metrics engine (`base.metrics/v1`) | Observe | W-0057 | 1 |
| W-0059 | `base observe report` + outcome scorecard v2 | Observe | W-0058 | 1 |
| W-0060 | Attribution: rule/skill firing and context-token ROI | Observe | W-0057 | 1 |
| W-0061 | `[observe]` config, retention, privacy controls | Observe | W-0055 | 1 |
| W-0062 | Baseline corpus: convert 20 historical runs; first outcome report | Observe | W-0057, W-0058 | 1 |
| W-0063 | Observe E2E on this repo + 3 synthetic fixture repos, human-agreement study (S1) | Observe / Skeptic | W-0059, W-0060, W-0062 | 1 |
| W-0064 | Fleet model + GitHub transport (auth, pagination, rate limits) | Fleet | W-0055 | 2a |
| W-0065 | `base fleet scan` live + offline, incremental cache | Fleet | W-0064 | 2a |
| W-0066 | `base fleet report` dashboard + trend snapshots | Fleet | W-0065 | 2a |
| W-0067 | `base fleet remediate` plan → PR campaign, capped and receipted | Fleet | W-0066 | 2a |
| W-0068 | Org policy packs and rollout drift | Fleet | W-0065 | 2a |
| W-0069 | GitHub App + scheduled workflow | Fleet / Release | W-0067 | 2a |
| W-0070 | Pack manifest v2 (capabilities, deps, provenance, checksum) | Registry | W-0055 | 2b |
| W-0071 | `base registry index` / `--verify`, git-backed, offline | Registry | W-0070 | 2b |
| W-0072 | `base registry publish` (sign, provenance, dry-run) | Registry | W-0071 | 2b |
| — | Deferred — field-proven registry score (requires central aggregation; v3.1, no item) | — | — | post-3.0 |
| W-0073 | Migrate packs to manifest v2 (bundled + upgrade path) | Registry / Docs | W-0070 | 2b |
| W-0074 | Runner protocol v1 + harness descriptors + fake-runner conformance | Runtime | W-0055 | 3 |
| W-0075 | `base run start/status/abort` | Runtime | W-0074 | 3 |
| W-0076 | Budget enforcement + cost meter | Runtime | W-0075, W-0058 | 3 |
| W-0077 | Risk-tiered approval policy | Runtime | W-0075 | 3 |
| W-0078 | `base run resume` + crash-safe handoff | Runtime | W-0075 | 3 |
| W-0079 | DSH runner + end-to-end delivery proof (S5) | Runtime / Platform | W-0074, W-0075, W-0076 | 3 |
| W-0080 | Performance and scale: 1k-repo fleet, 1M observe events, incremental sync | Platform | W-0065, W-0075 | 4 |
| W-0081 | Schema v4 migration (`base upgrade --to 4`) + compat fixtures | Architect | W-0055 | 4 |
| W-0082 | Adversarial audit #2 across the full surface | Red team | all | 4 |
| W-0083 | Docs, website, changelog, migration guide for v3 | Docs | all | 4 |
| W-0084 | Release v3.0.0: action `@v3`, installers, packages, provenance, attestation | Release | W-0082, W-0083 | 4 |
| W-0085 | Post-release dogfood on 3 external repos; friction → backlog or v3.0.1 | Lead / Skeptic | W-0084 | 4 |

### 8.3 Critical path

```text
W-0055 contract
   │
   ├─► W-0057 ─► W-0058 ─► W-0059 ─► W-0063        (Observe)
   ├─► W-0064 ─► W-0065 ─► W-0066 ─► W-0067        (Fleet)
   ├─► W-0074 ─► W-0075 ─► W-0076 ─► W-0079        (Run)
   └─► W-0070 ─► W-0071 ─► W-0072                  (Registry, parallel)
                       │
W-0052/53/54 ──────────┴─► W-0080 ─► W-0082 ─► W-0084 ─► W-0085
```

Phases 2a (Fleet) and 2b (Registry) run concurrently on separate squads. Phase 1 (Observe) is the
gating dependency for `W-0076`, so it must not slip.

### 8.4 Phases and exit criteria

**Phase 0 — Foundation (week 1, 7 items, $90–120).**
Exit: contract frozen at G1; mutation/fuzz/conformance infrastructure green; DSH adapter renders and
runs; `v3` builds on all three OSes; baseline timings recorded.

**Phase 1 — Observe (weeks 1.5–2.5, 7 items, $120–160).**
Exit: G2 — a human reviews an outcome report over this repo's historical corpus plus three
synthetic fixture repos and agrees with ≥ 90% of a 20-change sample; every uncertain value is
`inconclusive`, not guessed.

**Phase 2 — Fleet + Registry (weeks 2.5–4.5, 10 items, $180–230).**
Exit: G3 — a synthetic org (generated fixture fleet) is scanned, a remediation plan is reviewed, and
exactly one PR is opened against a sandbox repo with a receipt; registry verifies offline with 10
signed packs.

**Phase 3 — Run (weeks 4.5–5.5, 6 items, $130–170).**
Exit: G4 — a real work item is delivered by `base run --runner dsh` under a $5 cap, with gates,
evidence, and a verifiable receipt; the kill switch is demonstrated.

**Phase 4 — Harden & release (weeks 5.5–6.5, 6 items, $90–120).**
Exit: G5 — all S1–S10 green; adversarial findings dispositioned; docs drift-free; `3.0.0` tagged and
attested.

---

## 9. Verification model

**Per item.** Implementer writes tests; independent reviewer writes additional checks from the
contract; both run `base verify base`; evidence retained. No item closes on a claim.

**Per phase.** Full suite on three OSes, `base sync --check`, `base check`, `base doctor`, a
dogfood run on this repository, a 24-hour fuzz pass, and a mutation report for touched modules.

**Program.** A single program attestation at G5 binding: all item receipts, gate approvals, the
release artifact hashes, and the decision log.

**What is measured, not asserted:**

| Layer | Instrument |
|---|---|
| Unit/integration | `cargo test` (177 existing + new) |
| Test strength | `cargo-mutants` score per module (≥ 80% on `config`, `capability`, `integrity`, `pack`) |
| Robustness | `cargo-fuzz` targets + committed corpus (100k execs, zero crashes) |
| Adapter truth | golden fixtures per target, stamped with a verified-as-of date |
| Performance | `criterion` benches + explicit budgets (fleet 100 repos ≤ 10 min, 1M events ≤ 10 s) |
| Human truth | S1 agreement study; `inconclusive` when the data cannot support a number |

---

## 10. Gates

| Gate | When | Human sees | Artifact |
|---|---|---|---|
| **G0** plan approval | now | this plan | `approvals/plan-approval.md` |
| **G1** contract freeze | end of Phase 0 | SPEC delta, schemas, ADRs, adapter taxonomy | `approvals/contract-freeze.md` |
| **G2** observe proof | end of Phase 1 | outcome report (this repo + synthetic fleet) + agreement study | `approvals/observe-proof.md` |
| **G3** fleet safety | end of Phase 2 | sandbox scan, remediation plan, one PR + receipt | `approvals/fleet-safety.md` |
| **G4** runtime safety | end of Phase 3 | end-to-end `base run` transcript, budget, kill switch | `approvals/runtime-safety.md` |
| **G5** release | end of Phase 4 | S1–S10 evidence bundle, audit dispositions | `approvals/release.md` |

Every gate is recorded with `base approve`, bound to verifier evidence and `git-head`. The program
attestation is created with `base attest create`.

---

## 11. Budget and throughput

| Phase | Weeks | Items | Concurrency | Est. spend |
|---|---|---|---|---|
| 0 Foundation | 1 | 7 | 6 | $90–120 |
| 1 Observe | 1 | 7 | 6–8 | $120–160 |
| 2 Fleet + Registry | 2 | 10 | 8–10 | $180–230 |
| 3 Run | 1 | 6 | 8–10 | $130–170 |
| 4 Harden + Release | 1 | 6 | 6–8 | $90–120 |
| **Total** | **6.5** | **36** | | **$610–800** |
| Ceiling incl. 15% reserve | | | | **$750–900** |

Assumptions: ~$16–22 of agent time per work item at the observed item size, scaled for the higher
concurrency and the dedicated red team; concurrency compresses calendar, not total spend;
re-baseline at `G2` using the program's own `base observe` data.

**Spend discipline.** 60% of item-time on the feedback loop (Observe, Fleet, Run), 25% on
verification strength, 15% on platform/release. If adapters exceed 30% of spend, invoke R1.

---

## 12. Risks and kill criteria

| ID | Risk | Mitigation | Kill / pivot trigger |
|---|---|---|---|
| R1 | Adapter treadmill (7 surfaces, volatile) | runtime-class rule; one target per phase | > 30% of spend on adapters → ship with 6 + DSH, defer the rest |
| R2 | Telemetry leaks secrets or code | content-free schema; secret corpus; red team | any P0 leak → disable observe by default, fix, re-audit |
| R3 | Fleet writes cause damage | plan-first, cap, scoped token, sandbox org, receipts | any unintended write → fleet becomes read-only for v3 |
| R4 | `base run` runaway agent or spend | hard budget cap, kill switch, sandbox, approval gate | any uncapped spend → runtime ships opt-in + observed only |
| R5 | Over-engineering, no users | skeptic; synthetic scenario suite; dogfood quota (every 5 items → this repo end-to-end); adoption campaign after release | 2 reviews with no external artifact → stop feature work, dogfood, do not start the next phase |
| R6 | Schema migration breaks users | additive v4, fixtures, `--dry-run`, doctor | any manual-edit migration → block release |
| R7 | Swarm merge chaos | ownership map, 48h merges, integration branch | 2 consecutive red integrations → drop concurrency to 3 |
| R8 | Program exceeds budget | phase budgets, re-baseline at G2 | projected > $1,000 → stop at phase boundary, re-scope |
| R9 | No external fleet → metrics calibrated only against ourselves | synthetic fixtures from real harness payloads; label repository-local proof; post-release adoption campaign | G2 agreement < 80% → outcome metrics stay advisory, never gate a release |

**Global kill criteria.** If `G2` cannot produce metrics a human agrees with on this repo's corpus
plus the synthetic fleet, pivot to the governance/audit product (Observe dropped, Fleet narrowed to
posture + audit packets) rather than pushing the runtime. The runtime is only worth building on a
trustworthy measurement layer.

---

## 13. Definition of done

- [ ] All 36 active items closed with evidence and independent reviewer verdicts
- [ ] S1–S10 green, reproducible from a clean clone
- [ ] `v3` merged to `main`; `3.0.0` tagged; action `@v3` live
- [ ] Schema v4 documented; v2/v3 repos upgrade with zero manual edits
- [ ] Seven targets verified; DSH runtime adapter dogfooded on this repository
- [ ] Docs drift-free; no undocumented verb or config key
- [ ] Adversarial findings dispositioned (fixed or accepted with rationale)
- [ ] Program attestation verifies offline with the repository's trusted key
- [ ] Handoff written for v3.1 with the top five friction findings

---

## 14. First 48 hours after approval

1. Create `W-0050`–`W-0056`, populate the board, cut the `v3` branch and six worktrees.
2. Spawn Architect and Verification engineer; draft `docs/v3/CONTRACT.md` and the schema v4 ADR.
3. Split `src/config.rs` into section modules (prerequisite for safe parallel ownership).
4. Platform squad: discover DSH's documented surfaces; spike the runtime adapter against
   `base canon export --json`.
5. Record baselines: full `base verify base` timing, `cargo test` time, repo metrics.
6. Draft `docs/VERIFICATION.md` and wire the mutation/fuzz jobs as scheduled CI.
7. Book `G1` with a reviewable contract diff — no squad fans out before the freeze.

---

## Appendix A — Ownership map (single writer)

| Path | Owner |
|---|---|
| `src/cli.rs`, `src/commands/mod.rs`, `src/config/mod.rs` | Architect (Lead merges) |
| `src/config/{observe,fleet,run,registry}.rs` | respective squad |
| `src/observe/**`, `src/commands/observe.rs` | Observe |
| `src/fleet/**`, `src/commands/fleet.rs` | Fleet |
| `src/run/**`, `src/commands/run.rs` | Runtime |
| `src/registry/**`, `src/commands/registry.rs` | Registry |
| `src/render.rs`, `src/capability.rs`, `src/commands/hook.rs`, `src/commands/sync.rs` | Platform |
| `src/integrity.rs`, `src/attest.rs`, `src/commands/{verify,approve,attest,log}.rs` | Platform (lead review) |
| `tests/**`, `fuzz/**` | owning squad + Verification engineer |
| `docs/**`, `website/**`, `CHANGELOG.md`, `action.yml` | Docs/release |
| `.base/canon/**`, `.base/base.toml`, `.base/state/**` | Lead |

## Appendix B — Agent briefing contract

Every spawned agent receives: mission; the contract documents to read; owned paths; the item's
acceptance criteria; the evidence it must produce; the definition of done; escalation path; and the
explicit instruction that decisions go to `docs/DECISIONS.md` and lessons to
`.base/canon/knowledge/v3-<squad>.md`.

## Appendix C — Program artifacts

| Artifact | Path |
|---|---|
| Program plan | `.base/runs/2026-12-02-base-v3-program/plan.md` |
| Gate approvals | `.base/runs/2026-12-02-base-v3-program/approvals/` |
| Contract | `docs/v3/CONTRACT.md` |
| Verification model | `docs/VERIFICATION.md` |
| Outcome reports | `docs/observability/` (generated, committed) |
| Adversarial report | `.base/runs/<audit-slug>/findings.md` |
| Program attestation | `.base/runs/2026-12-02-base-v3-program/evidence/attestation.dsse.json` |
