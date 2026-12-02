# Run supervisor and runners

`base run` supervises a declared runner against a work item. Base owns the budget, the event stream,
the receipts, and the risk gate; the runner owns the model.

## Runner descriptors

A descriptor lives at `.base/runners/<name>.toml` and must match `base.runner/v1`:

```toml
schema = "base.runner/v1"
name = "dsh"
command = "dsh"
args = ["exec", "{work_item}"]
cwd = "{repo}"
env = ["CI"]
event-source = "stdout"        # or "file"
event-file = "{run_dir}/session.jsonl"
heartbeat-seconds = 60
capabilities = ["fs.read", "shell.exec"]
```

Validation is strict: the `name` must equal the file stem, `command` is required, `file` sources
require `event-file`, `heartbeat-seconds` must be 1–3600, and `capabilities` are limited to the IR
(`fs.read`, `fs.write`, `shell.exec`, `git.push`, `mcp.call`, `net.fetch`, `web.search`).

Descriptors are read from the repository form only. The authoritative
`[run.runners.<name>]` table arrives with schema v4 (see `docs/UPGRADING.md`).

## Tokens

Arguments, `cwd`, and `event-file` may contain exactly these tokens:

| Token | Value |
|---|---|
| `{repo}` | project root, POSIX separators |
| `{run_id}` | run slug |
| `{run_dir}` | run folder |
| `{work_item}` | work item id |
| `{session}` | session id, or empty |
| `{budget_usd}` | effective USD cap |
| `{event_file}` | resolved event file |

Anything else that still looks like `{token}` fails the spawn; tokens are never passed through.

## Environment

Base sets `BASE_RUN_ID`, `BASE_RUN_DIR`, `BASE_WORK_ITEM`, `BASE_BUDGET_USD`, `BASE_RESUME` (`1` on a
resumed attempt), and `BASE_SESSION` when a session is bound. It **removes** `BASE_SIGNING_KEY` and
`BASE_ATTEST_KEY`, and only forwards variables named in the descriptor's `env` list.

## Event stream

Runners emit newline-delimited `base.event/v1` to stdout or to the event file. Attribute sets are
closed per event type. The supervisor validates every line and meters `cost.tick`:

```json
{"schema":"base.event/v1","ts":"2026-12-02T12:00:01.000Z","type":"cost.tick","run":"2026-12-02-w-0001","work_item":"W-0001","attrs":{"tokens_in":1000,"tokens_out":500,"usd":0.42,"source":"measured"}}
```

A tick without `usd` is recorded as incomplete (`cost_incomplete: true`); Base never invents a price.

## Commands

```console
base run start <work-item> --runner <name> --budget <usd> [--max-tokens N] [--max-wall-minutes M] \
  [--risk-path <path>]... [--allow-high-risk] [--dry-run]
base run status [<run>] [--json]
base run resume <run> --budget <usd> [--runner <name>]
base run abort <run> [--reason <text>]
```

`--runner` falls back to `[run].default-runner`. `--budget`, `--max-tokens`, and
`--max-wall-minutes` are **narrowing overrides**: the effective cap is `min(flag, [budget].*)`, so a
flag can never raise a configured ceiling. At least one USD cap is required to start.

## Budget enforcement

The supervisor streams events while the runner works. On a USD, token, or wall-clock breach it
terminates the runner **and its descendants** (`taskkill /T` on Windows, a descendant walk on Unix)
and writes an aborted receipt with `budget_exceeded: true`. A runner that keeps working after
`SIGTERM` is recorded as a failure; the kill still proceeds.

## Risk tiers

`.base/run-tiers.toml` maps globs to tiers:

```toml
schema = "base.run.tiers/v1"
low = ["docs/**", "tests/**"]
high = [".github/**", "src/security/**"]
```

High wins. A high tier refuses the start unless `--allow-high-risk`. Paths are normalized first:
`..`, absolute paths, drive letters, and empty segments fail closed as high. An unknown scope (no
`--risk-path`) is **medium**, never low. The receipt records `risk_tier`, `risk_paths`, and the
policy digest.

## Receipts and resume

`.base/runs/<date>-<item>/run.json` records the runner, outcome, exit code, event count, spend,
tokens, budget flags, risk classification, and whether the attempt was resumed. Event bytes stay in
`session.jsonl`.

`run resume` reuses the run folder and exports `BASE_RESUME=1`. The event file is appended and events
are deduplicated by `id` (else content hash); prior spend and tokens are carried into the new attempt
so a resumed run cannot re-spend its cap. A completed run cannot be resumed. `run abort` kills a live
runner and wins over the supervisor's final write.

## DeepSeek Harness adapter

`integrations/dsh/` contains a descriptor and adapter. Probe mode (default) performs a real
`base canon export --json`, validates it, writes `canon.json`, and emits a protocol-correct stream
without a model. Live mode invokes `dsh exec` and exits `30` when the CLI is absent — as it is in the
reference environment. **The live DSH end-to-end proof (S5) is therefore unverified.**

## Known limits

- `child.kill` semantics differ by platform; the descendant walk relies on `ps` on Unix and
  `taskkill` on Windows.
- Auto-approval of low-risk stage gates is **not wired**; Base never writes an approval artifact
  automatically, and a `done` verdict remains human-only.
- A stdout runner cannot replay per-event history on resume; totals come from the receipt.
