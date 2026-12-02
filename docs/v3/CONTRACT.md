# Base v3.0 — interface contract

**Status:** frozen pending `G1` (contract-freeze gate). This document describes **target** v3.0
behavior. Until v3.0 ships, [`docs/SPEC.md`](../SPEC.md) remains the shipped contract; this file is
an intent document and changes only through the process in §11.

**Version:** `base.contract/v3.0` (rev 2) · **Owner:** Architect · **Approver:** Lead

---

## 0. How to read this document

- **MUST / MUST NOT** are release-blocking. A violation requires a contract change, not a workaround.
- Every interface is minimal on purpose. Adding a field is cheap; changing a meaning is not.
- Every interface names its conformance test (§10). An interface without a test is not verified — the
  test may land with the implementation, but it may never be silently dropped.
- Versioned identifiers (`base.event/v1`, …) appear in artifacts and are checked by readers.
  Unknown versions are rejected, never coerced.
- Where "canonical JSON" appears it means **RFC 8785 JCS**, and every digest is `sha256:` over the
  exact bytes stated.

---

## 1. Adapter classes

Base currently compiles canon to files (`render`) and binds lifecycle hooks (`hook`). v3 adds a
third class, `runtime`, where the harness loads canon through a Base-owned interface instead of a
generated copy.

| Class | Definition | Drift risk | Examples |
|---|---|---|---|
| `render` | Base computes and writes a managed file at `sync` time; the manifest owns its hash | Base→file→harness can drift if the harness changes | `CLAUDE.md`, `AGENTS.md`, `.cursor/rules/*`, `.gemini/*` |
| `hook` | The harness invokes a Base command at a lifecycle event | protocol versioning only | `base __hook pre-tool` / `observe` on all targets |
| `runtime` | The harness reads canon through a Base interface while it runs | none by construction | DSH plugin calling `base canon export --json` |

**Rules.**

- A target MUST declare a class and a per-surface fidelity (`native`, `native-hook`,
  `partial-hook`, `hybrid-hook`, `assisted`, `advisory`) for every surface it claims.
- A `runtime` target MUST degrade to `render` if the interface is unavailable; the degradation is
  reported by `base check`, never silent.
- **No hand-written adapter for an eighth or later target.** Adding a target requires either a
  declared `runtime` surface or a `render`/`hook` surface that passes the conformance suite in §10.
  Adapter maintenance is the program's largest unbounded cost.

**Runtime-interface command.**

```console
base canon export [--format json] [--target <target>] [--include-global] [--stamp]
```

Read-only, deterministic, no side effects. Schema `base.canon-export/v1`:

```json
{
  "schema": "base.canon-export/v1",
  "config_digest": "sha256:…",
  "definitions": [
    {"kind": "rule", "id": "…", "source_tier": "project|pack:<id>", "body_path": "rel/posix/path",
     "frontmatter": {}, "resources": []}
  ],
  "targets": {"<target>": {"class": "render|hook|runtime", "surfaces": {"<surface>": "<fidelity>"}}}
}
```

- `config_digest = sha256(JCS({"intent": sha256(base.toml bytes), "lock": sha256(base.lock bytes)}))`.
- Scope is the project by default; `$BASE_HOME` global definitions are excluded unless
  `--include-global` is passed. A personal library never leaks into a repository artifact by default.
- `body_path` is repo-relative POSIX.
- `generated_at` is emitted **only** with `--stamp`, and is never part of the deterministic payload
  or its digest.

---

## 2. Event schema — `base.event/v1`

### 2.1 Envelope

```json
{
  "schema": "base.event/v1",
  "id": "sha256:9f2a…",
  "ts": "2026-12-02T15:04:05.123Z",
  "type": "session.tool",
  "session": "v3-observe",
  "run": "2026-12-02-v3-contract",
  "work_item": "W-0055",
  "harness": "claude",
  "target": "claude",
  "truncated": false,
  "attrs": {}
}
```

| Field | Required | Rule |
|---|---|---|
| `schema` | yes | literal `base.event/v1` |
| `id` | yes | `sha256:` over the JCS encoding of the event **without** `id`, plus one `\n` |
| `ts` | yes | RFC 3339 UTC, millisecond precision |
| `type` | yes | one of §2.2 |
| `session` | no | `BASE_SESSION`; absent when unbound |
| `run` | no | run slug; required for run/verifier/approval types |
| `work_item` | no | `W-NNNN`; required for run/verifier/approval/work types |
| `harness` | no | reporting harness identity |
| `target` | no | adapter target |
| `truncated` | no | envelope-level boolean; `true` only when optional attributes were dropped |
| `attrs` | yes | closed per §2.2; `{}` when the type defines none |

### 2.2 Types and attributes

Attribute keys are **closed**: an unknown key is a contract violation, not a forward-compatible
extension. New fields require `base.event/v2`.

| `type` | `attrs` | Also required |
|---|---|---|
| `session.start` | `protocol` int, `base_version` str | — |
| `session.tool` | `tool` str, `capability` IR name, `decision` `allow\|deny\|observe`, `path` str (optional), `rule_id` str (optional), `duration_ms` int (optional) | — |
| `session.end` | `reason` `exit\|timeout\|error` | — |
| `run.start` | `pipeline` str, `runner` str (optional) | `run`, `work_item` |
| `run.end` | `outcome` `completed\|aborted\|failed`, `duration_ms` int, `receipt_sha256` str (optional) | `run`, `work_item` |
| `verifier.result` | `suite` str, `outcome` `pass\|fail\|inconclusive`, `checks_total` int, `checks_failed` int, `duration_ms` int, `receipt_sha256` str | `run`, `work_item` |
| `approval.request` | `gate` str, `tier` `low\|medium\|high` (optional) | `run`, `work_item` |
| `approval.decision` | `gate` str, `verdict` `approved\|denied`, `actor` `human\|auto`, `tier` (optional), `policy_sha256` str (optional), `receipt_sha256` str | `run`, `work_item` |
| `work.move` | `from` status, `to` status, `verdict` `pass\|fail` (optional) | `work_item` |
| `cost.tick` | `tokens_in` int, `tokens_out` int, `model` str, `usd` decimal-string (optional), `source` `measured\|estimated` | `run` |

`verifier.result` and `approval.decision` are **metric-bearing**: without a resolvable signed
receipt they are recorded as `self_asserted` and excluded from every metric (see §9 I10).

### 2.3 Redaction invariants (release-blocking)

Events are **deny-by-default**. Only the fields above may be written.

**MUST NOT contain:** file contents, prompts, model responses, command strings, command output,
environment values, hostnames, absolute paths, user names, remote URLs with credentials, or any
value matching a configured `observe.redact-paths` / `[security].deny-read-paths` glob.

**MUST transform:**

| Input | Emitted |
|---|---|
| `session.tool.path` inside the repo | normalized repo-relative POSIX path |
| `session.tool.path` outside the repo | literal `<external>` |
| `session.tool.path` matching a redact glob | the event is **dropped** and counted in `diagnostics.dropped_events` |
| command | never emitted; only `capability` and `tool` |
| model identifier | vendor-neutral string, no key or endpoint |

`redact.rs` MUST fail closed: an event it cannot prove safe is dropped and counted, never partially
written.

### 2.4 Storage, ordering, and integrity

- Hooks and runners write to the **spool**: `.base/observe/spool/<session>.jsonl`. Only
  `base observe ingest` commits spool events into the store, under the project lock.
- Store: append-only NDJSON at `.base/observe/events/<YYYY-MM-DD>.jsonl`, date from `ts` in UTC.
  A writer appends only to the file for its event's UTC date and never rewrites an existing line.
  Backfill (W-0062) is permitted; readers sort by `(ts, id)`.
- One event per line, UTF-8, maximum **8 KiB**. Optional attributes are dropped first and
  `truncated = true` is set **before** `id` is computed. If the envelope alone exceeds 8 KiB the
  event is dropped and counted — never truncated.
- Events are immutable. Corrections are new events. Readers deduplicate on `id`; a later event with
  an existing `id` is ignored and counted.
- Rollups at `.base/observe/rollups/<YYYY-MM>.json` carry `schema: "base.rollup/v1"` and an
  `event_watermark`; they are a cache. `base observe report` computes from events and may use a
  rollup only when its watermark matches.

---

## 3. Metrics schema — `base.metrics/v1`

### 3.1 Descriptor

```json
{
  "schema": "base.metrics/v1",
  "id": "gate_block_rate",
  "unit": "per-100",
  "window": {"from": "2026-11-01", "to": "2026-12-01"},
  "group": {"dimension": "rule_id", "value": "no-secret-commits"},
  "value": 3.2,
  "status": "ok",
  "n": 23,
  "formula": "denies / tool_events * 100",
  "inputs": ["base.event/v1"]
}
```

`status` is `ok` or `inconclusive`; `inconclusive` requires `reason` ∈
`insufficient_n | missing_input | unparseable_input | pricing_unknown`. A grouped metric emits one
descriptor per group value, each with its own `n`.

### 3.2 Definitions

| ID | Unit | Definition | `inconclusive` when |
|---|---|---|---|
| `verified_change_rate` | ratio | work items moved to `done` whose latest **signed** `verifier.result` is `pass`, over all items moved to `done` | `n < 5`; unsigned results are excluded and counted |
| `rework_rate` | ratio | items with ≥ 1 signed `fail` result before their passing result, over passing items | `n < 5` |
| `gate_block_rate` | per-100 | `session.tool` events with `decision = deny`, per 100 tool events, grouped by `rule_id` | no tool events |
| `cost_per_shipped_change` | USD | Σ `cost.tick.usd` ÷ shipped changes | any tick lacks `usd` and no pricing entry exists |
| `time_to_green_hours` | hours | median `run.start` → first signed passing `verifier.result` per item | `n < 5` |
| `human_minutes_per_approval` | minutes | median `approval.request` → `approval.decision` where `actor = human`; entries over 24h are excluded and counted | `n < 5` |

Rules: never invent a value; `value` is omitted when `inconclusive`. Ratios round to 4 decimals, USD
to cents, hours/minutes to 1 decimal. Orphan events (missing `work_item`) are excluded and counted
in `diagnostics.orphan_events`.

### 3.3 Report

`base observe report --format json` emits
`{schema:"base.metrics.report/v1", generated_at, window, metrics:[descriptor], diagnostics:{self_asserted_events, orphan_events, items_without_evidence}}`.

Ingest-level facts (`dropped_events`, `malformed`, `duplicate_events`) stay on the `observe ingest`
report, where they are known; the metrics report carries only what the computation can observe.
`items_without_evidence` counts done items with no receipt-bound verifier result — they remain in
the denominator, and the number exists so a low rate is never read without that context.

---

## 4. Runner protocol — `base.runner/v1`

### 4.1 Descriptor and location

`[run.runners.<name>]` in `.base/base.toml` is authoritative. `.base/runners/<name>.toml` is the
repo-local form with the identical key set; declaring the same name in both places is an error, not a
merge.

```toml
[run.runners.dsh]
command = "dsh"
args = ["run", "--work-item", "{work_item}"]
cwd = "{repo}"
env = ["DSH_MODE"]                    # names only; values come from the environment, never literals
event-source = "stdout"               # stdout | file
event-file = "{run_dir}/session.jsonl"  # required when event-source = "file"
heartbeat-seconds = 30
capabilities = ["fs.read", "fs.write", "shell.exec"]
```

Substitutions: `{repo}`, `{run_id}`, `{run_dir}`, `{work_item}`, `{event_file}`, `{budget_usd}`.
`{budget_usd}` is the **effective** cap and expands to the empty string when only token or wall
caps are set. The supervisor exports `BASE_RUN_ID`, `BASE_RUN_DIR`, `BASE_WORK_ITEM`, `BASE_SESSION`,
`BASE_BUDGET_USD` (same rule), and scrubs `BASE_SIGNING_KEY` / `BASE_ATTEST_KEY` before spawn.

### 4.2 Stream, states, and exits

- The runner emits `base.event/v1` NDJSON on the declared source.
- Run states: `queued | running | stalled | completed | aborted | failed`.
- Silence beyond `3 × heartbeat-seconds` writes a `runner.stalled` diagnostic and moves the run to
  `stalled` — not failed — so it can resume.
- **Runner exit codes** (`0/10/20/30/40` = completed / policy denied / budget exceeded / failure /
  timeout) are internal. **`base run` always maps them to its own contract:** `0` success, `1` any
  non-success (detail in `--json.reason` ∈ `policy_denied|budget_exceeded|runner_failure|timeout|stalled|internal`),
  `2` usage. A script never branches on a runner's code.
- **Kill:** `SIGTERM`, 10-second grace, `SIGKILL`. Windows: terminate the process tree. A kill always
  writes `run.end(outcome="aborted")` and a receipt.
- **Resume:** `base run resume <run>` re-spawns with `BASE_RESUME=1`; the runner MUST tolerate replay
  and MUST NOT duplicate an existing `event.id`.

### 4.3 Budget

- Caps live only in `[budget]` (`max-usd`, `max-tokens`, `max-wall-minutes`). At least one cap is
  required to start a run; `[run]` carries no cap of its own.
- `--budget <usd>` is a **narrowing override**: effective `max-usd = min(--budget, [budget].max-usd)`.
  A flag can never raise a configured cap.
- The supervisor meters `cost.tick` and local elapsed time. On breach it signals immediately and
  writes `run.end(outcome="aborted")`, a receipt with `budget_exceeded = true`, and exits `1` with
  `--json.reason = "budget_exceeded"`. A runner that keeps calling tools after `SIGTERM` is recorded
  as `runner_failure`, and the kill still proceeds.
- Measured vs estimated spend is recorded per tick (`source`) and labelled in the receipt.

### 4.4 Fake runner (conformance)

`tests/fixtures/runners/scripted` replays a committed event script and is the reference
implementation of this section. Every runner adapter must pass the same suite: clean run, budget
breach, stall, resume, kill, policy denial.

---

## 5. Registry — `base.registry/v1`

### 5.1 Pack manifest (`pack.md` frontmatter)

```yaml
schema: base.pack/v2
id: security-review
version: 1.3.0
requires-base: ">=3.0.0, <4.0.0"
capabilities: [hooks, verifiers]
dependencies:
  - id: software-delivery
    version: "^1.2"
provenance:
  source: https://github.com/smithdak/base-packs
  ref: v1.3.0
  commit: 4a1f…
checksum: sha256:…
```

- **Trust:** the detached `pack.dsse.json` (D-047) is authoritative for pack authorship. `checksum`
  is tree-drift protection only: it covers sorted paths and file digests of the canonical pack tree,
  excluding the manifest's own `checksum` line.
- DSSE is pinned: PAE per the DSSE spec, `payloadType = application/vnd.base.pack.v2+json`, `keyid`
  required. Verification uses `[trust].trusted-keys` and `allowed-pack-signers`.
- `dependencies` resolve against the local library; an unsatisfied dependency is a hard failure.

### 5.2 Index and anti-rollback

```text
index.json        # {schema:"base.registry/v1", index_version, updated_at, packs:[{id, versions:[{version,path,digest,requires_base}]}]}
index.json.dsse   # detached DSSE over the exact index.json bytes, payloadType application/vnd.base.registry.index.v1+json
packs/<id>/<version>/…
```

`.base/registry/index.lock` records
`{index_version, previous_sha256, commit, index_sha256, keyid, signature}`. A fetched index is
rejected unless `index_version` is strictly greater than the lock and `previous_sha256` matches the
current `index_sha256`; this blocks silent downgrade and revoked-pack resurrection. `--verify` checks
the signature (or `--public-key`), every pack digest, and `requires-base`, fully offline.

Trust switches: `[trust].require-signed-packs` is the single source of truth.
`[registry].require-signed`, if present, defaults to it and may only narrow, never widen.

### 5.3 Publish

`base registry publish --pack <id>` signs the manifest, computes the checksum, bumps
`index_version`, and opens a PR to the index repository. `--dry-run` prints the change and writes
nothing. The standing default-branch denial applies.

### 5.4 Field score — deferred

A field-proven score requires central aggregation of adopter telemetry, which contradicts the
no-required-server principle and has no v3 verb. `scores/` is reserved in the index layout and the
feature moves to v3.1 (plan item `W-0073`, deferred).

---

## 6. Config v4

### 6.1 Shape

```toml
version = 4
requires-base = ">=3.0.0, <4.0.0"

[observe]
enabled = true                   # new repositories; upgraded repositories get false
retention-days = 90
redact-paths = [".env", ".env.*", "**/*.pem", "**/*.key"]

[observe.pricing]
"claude-opus" = { input-per-mtok = 15.0, output-per-mtok = 75.0 }

[fleet]
orgs = []
cache-ttl-minutes = 60
read-only = true

[run]
default-runner = "dsh"

[run.runners.dsh]
command = "dsh"
args = ["run", "--work-item", "{work_item}"]
event-source = "stdout"

[run.risk-tiers]
low = ["docs/**", "tests/**"]
high = [".github/**", "src/security/**"]

[budget]
max-usd = 25.0
max-tokens = 2_000_000
max-wall-minutes = 120

[registry]
index = "https://github.com/smithdak/base-packs"
```

`enabled = false` semantics: hooks emit no events, `run` records only `run.*` lifecycle events,
`observe ingest` and `observe report` refuse with the upgrade/enable instruction. Nothing is silently
collected.

### 6.2 Validation

| Field | Rule | Default |
|---|---|---|
| `observe.retention-days` | `1..=3650`; enforced only by explicit `base observe prune` | `90` |
| `observe.redact-paths` | glob list, no traversal | `[security]` deny list |
| `observe.pricing.*` | positive decimals | none (cost `inconclusive`) |
| `fleet.cache-ttl-minutes` | `1..=1440` | `60` |
| `run.default-runner` | must exist in `[run.runners]` | `dsh` |
| `run.risk-tiers.*` | glob lists; highest matching tier wins; empty table = every gate needs a human | `{}` |
| `budget.*` | positive; at least one cap when `[run]` is used | none |

Unknown fields are rejected (`deny_unknown_fields`). `base check` reports effective values and any
degraded feature.

### 6.3 Migration

`base upgrade --to 4` is idempotent and atomic. It writes defaults for unset keys and **rewrites
`requires-base` to `>=3.0.0, <4.0.0`** — a documented exception, because `requires-base` is
machine-owned, not user intent. It MUST NOT enable `observe`, `fleet`, or `run`.

Legacy repositories are read through the unchecked-version path used by `base upgrade`, `base doctor`,
and `base ingest`; every other command fails fast with an explicit upgrade instruction and exit `1`.
Generated hooks report not-ready until the requirement is raised.

### 6.4 Section registry (implementation shape)

`src/config/` exposes one module per section (`observe.rs`, `fleet.rs`, `run.rs`, `registry.rs`),
each owning its struct, defaults, and validation. `config/mod.rs` composes them and stays the only
file the Architect edits. The physical split lands with the first section (`W-0061`); until then
`config.rs` remains single-file and no squad edits it.

---

## 7. CLI surface freeze

New verbs and flags (all support `--json`):

```console
base canon export [--format json] [--target <target>] [--include-global] [--stamp]
base observe ingest [--since <date>] [--json]
base observe report [--format text|json|html] [--since <date>] [--repo <path>]
base observe attribution [--rule <id>] [--json]
base observe prune [--before <date>] [--dry-run]
base fleet scan --org <org> [--incremental] [--offline <dir>] [--json]
base fleet report [--format html|json] [--out <path>]
base fleet remediate [--plan|--apply] [--max-prs <n>]
base fleet policy [--check|--rollout] [--pack <id>]
base run start <work-item> --runner <name> [--budget <usd>] [--dry-run]
base run status [<run>] [--json]
base run resume <run>
base run abort <run> [--reason <text>]
base registry index [--from <git-url>] [--verify] [--json]
base registry publish --pack <id> [--key-file <path>] [--dry-run]
```

**JSON top-level keys are part of the contract:**

| Command | Required keys |
|---|---|
| `observe report` | `schema`, `generated_at`, `repo`, `window`, `metrics`, `diagnostics` |
| `fleet scan` | `schema`, `org`, `generated_at`, `repos`, `summary`, `cache` |
| `run status` | `schema`, `run`, `work_item`, `runner`, `state`, `budget`, `gates`, `events` |
| `registry index` | `schema`, `index`, `packs`, `verified`, `signatures` |

**Exit codes:** `0` success, `1` failure (validation, drift, policy, budget — detail in `--json`),
`2` usage. v3 adds no new exit-code semantics.

**SemVer promise:** within `3.x`, existing verbs, flags, JSON keys, exit codes, and generated file
paths are additive-only. Removal requires `4.0.0`.

> `docs/SPEC.md` §7 and `tests/spec.rs::COUNT_WORDS` are updated **with** the `canon export`
> implementation (W-0056), not at G1, so the spec tether stays green throughout.

---

## 8. Compatibility matrix

| Repo schema | Base 2.x | Base 3.0 |
|---|---|---|
| v2 | full | normal commands refuse (`requires-base`); `upgrade`, `doctor`, `ingest` read via the unchecked path and instruct; `base upgrade` → v4 |
| v3 | full (writer) | normal commands refuse (`requires-base`); `base upgrade --to 4` upgrades in place |
| v4 | refuses | full |

`base doctor` reports the effective schema, the migration path, and every feature degraded by the
current schema.

---

## 9. Security invariants

| ID | Invariant | Enforcement |
|---|---|---|
| I1 | No event contains content, prompts, command strings, or secrets | deny-by-default serializer + redaction corpus test |
| I2 | Events are size-bounded and never partially written | 8 KiB cap + atomic line append |
| I3 | Out-of-repo paths collapse to `<external>`; redacted-path events are dropped | path normalizer + test |
| I4 | Fleet tokens exist only in env; never in artifacts | transport module + artifact scan test |
| I5 | Fleet writes are plan-first, capped, scoped, receipted | `--apply` + cap + receipt |
| I6 | `base run` cannot start without a budget cap; kill switch always works | supervisor + E2E kill test |
| I7 | Registry artifacts verify before adoption, including anti-rollback | offline test + downgrade test |
| I8 | Every new file read is symlink/reparse-safe | existing `probe_relative_path` reuse + test |
| I9 | Default-branch pushes remain denied in every new path | standing denial, tested for `fleet`/`run`/`registry` |
| I10 | Metric-bearing events are attributable and tamper-evident | spool + signed-receipt resolution at ingest; unverifiable events are `self_asserted` and never affect metrics |
| I11 | `.base/observe/**` and `.base/registry/**` are write-protected like the rest of the control plane | pre-tool hook protection + test |

---

## 10. Conformance test commitment (frozen at G1, green before G5)

| ID | Test | Owning item | Location |
|---|---|---|---|
| C1 | Event envelope round-trip for all ten types; unknown field rejected; `id` vectors across writers (hook, runner, ingest) | W-0057 | `tests/contract_event.rs` |
| C2 | Redaction corpus (≥ 100 secret/content samples) emits none; oversize truncates safely or drops | W-0057 | `tests/contract_redaction.rs` |
| C3 | Metrics: `inconclusive` rules, grouping, rounding, window boundaries, `n < 5`, orphan/self-asserted exclusion | W-0058 | `tests/contract_metrics.rs` |
| C4 | Fake runner: clean run, budget breach, stall, resume, kill, policy denial; exit-code mapping | W-0075 | `tests/contract_runner.rs` |
| C5 | Registry: offline verify, tampered digest fails, downgrade rejected, unsatisfied dependency fails | W-0071 | `tests/contract_registry.rs` |
| C6 | Config: defaults, unknown-field rejection, `upgrade --to 4` idempotence and `requires-base` rewrite | W-0082 | `tests/contract_config.rs` |
| C7 | CLI surface parity: every documented verb/flag exists; JSON top-level keys match | W-0056 | `tests/contract_cli.rs` |
| C8 | Canon export: determinism, digest stability, project-only scope, fidelity+class per target | W-0056 | `tests/contract_export.rs` |

The G1 bar: this table is accepted as the commitment, with each test assigned to the item that
implements its surface. Each test MUST pass before its owning item closes, and all eight MUST pass on
all three operating systems before G5. An interface is not verified until its test exists.

---

## 11. Change control

1. Contract changes require an ADR (`docs/DECISIONS.md`) and Lead sign-off at or after G1.
2. Additive changes to an existing `base.*/v1` schema are allowed only if readers can ignore the
   addition; otherwise a `v2` identifier is required.
3. Every contract change updates the conformance tests in the same change.
4. The frozen contract is recorded in the program attestation at G5 by digest.

### Change log

| Rev | Date | Change | ADR |
|---|---|---|---|
| 1 | 2026-12-02 | Initial freeze draft | D-049–D-053 |
| 2 | 2026-12-02 | Independent review fixes: gate sequencing, `requires-base` migration, closed-attribute contradictions, event authenticity, registry trust pinning and rollback, runner descriptor unification, exit-code mapping, canonical JSON, retention/rollups | D-054 |
| 3 | 2026-12-02 | Metrics report diagnostics clarified against implementation; `approval.decision` gains the `receipt_sha256` attribute its metric-bearing status requires | D-055 |
