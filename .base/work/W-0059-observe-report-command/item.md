---
id: W-0059
title: Observe report command
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Observe report command

## Acceptance Criteria

- [x] `base observe report` renders text, JSON, and self-contained HTML
- [x] Default window is the last 30 UTC days; `--since` and `--repo` are supported
- [x] Inconclusive metrics show their reason; diagnostics are visible
- [x] Integration test covers ingest then report in all three formats
- [x] SPEC and README observe rows updated; tether green

## Evidence

- `src/commands/observe.rs` — report handler, text table, escaped self-contained HTML
- `tests/observe_report.rs` — ingest → JSON/text/HTML, grouped deny rate, diagnostics
- `base verify base --run 2026-12-02-observe-report` → Pass (205 tests)
- Evidence: `.base/runs/2026-12-02-observe-report/evidence/verifications/`
