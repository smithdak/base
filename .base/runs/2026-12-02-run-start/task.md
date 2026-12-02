# Task — run supervisor (W-0075)

## Request

Give Base the `run` verb: start a declared runner against a work item, capture its event stream and
receipt, report status, and abort an incomplete attempt.

## Scope

- `base run start <work-item> --runner <name> [--budget <usd>] [--dry-run]`.
- `base run status [<run>] [--json]`.
- `base run abort <run> [--reason]`.
- Run folder `.base/runs/<date>-<item>/` with `run.json` receipt + `session.jsonl`.

## Acceptance criteria

- A start requires a budget cap, spawns the runner, validates its events, and writes a receipt with
  outcome, exit code, and event count.
- A second start for the same work item fails on the existing run folder.
- `status` reports the latest or named run; `abort` refuses a finished run and marks an incomplete one.
- Dry run prints the plan and creates nothing.
- Integration test drives the real binary with the scripted runner.
- Verifier green.
