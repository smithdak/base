---
id: W-0066
title: Fleet report and trend
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Fleet report and trend

## Acceptance Criteria

- [x] Each fleet scan writes a committed snapshot under `.base/fleet/snapshots`
- [x] `base fleet report` renders JSON and self-contained HTML with a delta against the previous snapshot
- [x] Added and removed repositories are named in the delta
- [x] The `--out` flag writes the report to a file
- [x] Reporting with no snapshots is an explicit error

## Evidence

- `src/fleet/report.rs` — snapshot load/save, delta computation, escaped self-contained HTML
- `tests/fleet_report.rs` — two scans, regression + removal + addition, JSON and HTML assertions,
  `--out` writes while stdout stays clean; empty history errors with the next action
- `base verify base --run 2026-12-02-fleet-report` → Pass (222 tests)

## Notes

The first snapshot's delta is measured against zero, so every repo appears as added — deliberate:
there is no prior state to regress from.
