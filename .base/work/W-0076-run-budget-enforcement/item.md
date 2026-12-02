---
id: W-0076
title: Run budget enforcement
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-3
---

# Run budget enforcement

## Acceptance Criteria

- [x] The supervisor streams events instead of waiting for exit
- [x] A USD cap breach kills the runner and receipts `budget-exceeded`
- [x] Token and wall caps are enforced with the same abort path
- [x] Cost totals are recorded and unknown pricing is flagged, never assumed
- [x] A spending scripted runner is killed promptly in a test

## Evidence

- `src/run/supervisor.rs` — stdout channel + event-file tail polling, `Meter`, cap checks, kill, receipt fields
- `tests/run_budget.rs` — $6 tick under a $5 cap exits non-zero with `budget-exceeded`, spent $6, and
  finishes in under a second; token cap aborts the same way; a tick without `usd` completes with
  `cost_incomplete: true` and `spent_usd: 0`
- `base verify base --run 2026-12-02-run-budget` → Pass (249 tests)

## Notes

`child.kill()` terminates the direct child only; a runner that spawns grandchildren must clean them
up itself. Wall cap is opt-in (`--max-wall-minutes`); the `[budget]` config defaults arrive with
schema v4.
