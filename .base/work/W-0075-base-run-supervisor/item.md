---
id: W-0075
title: Base run supervisor
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-3
---

# Base run supervisor

## Acceptance Criteria

- [x] `run start` spawns a declared runner for a work item and writes a receipt
- [x] A budget cap is required to start and is recorded on the receipt
- [x] `run status` reports the latest run and its event count
- [x] `run abort` refuses a finished run and marks an incomplete one
- [x] Dry run writes nothing
- [x] Integration test covers start, status, abort, and duplicate slug

## Evidence

- `src/run/supervisor.rs` — slugging, work-item lookup, spawn/wait, event capture, receipt, status, abort
- `src/commands/run.rs` — `run start/status/abort`; non-completed runs exit non-zero with the reason
- `tests/run_start.rs` — receipt (`completed`, 4 events, exit 0, $5), duplicate slug, missing budget,
  dry-run no folder, abort refuses finished and marks incomplete
- `base verify base --run 2026-12-02-run-start` → Pass (246 tests)

## Finding: Windows verbatim paths reached the child

The supervisor passed `\\?\C:\...` paths with mixed separators to the runner; Python rejected the
event-file path. Token substitution now strips the verbatim prefix and renders forward slashes.

## Notes

`run start` blocks until the runner exits; `abort` only marks an incomplete receipt and does not kill
a concurrent process. Kill/stream supervision arrives with the budget and resume slices.
