---
id: W-0080
title: 'Scale: fleet, observe, incremental sync'
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-4
---

# Scale: fleet, observe, incremental sync

## Acceptance Criteria

- [x] A scale harness generates a 1,000-repo offline fleet and scans it cold and incrementally
- [x] A 1,000,000-event observe spool ingests and reports committed counts
- [x] A second sync writes nothing and leaves generated files byte-identical
- [x] Results are recorded as evidence with timings, not asserted from intuition
- [x] The harness is repeatable from one command

## Evidence

- `scripts/scale_check.py` — fleet, observe, and sync sections with hard assertions
- `.base/runs/2026-12-02-scale/scale.json` — release-binary results:
  - fleet 1,000 repos: cold **1.005 s**, warm **0.107 s**, 0 errors, 1,000 cache hits
  - observe 1,000,000 events (221 MB): **904 s**, 1,000,000 committed, 0 duplicates
  - sync: first 25 written, second **0 written / 25 unchanged**, `AGENTS.md` mtime unchanged
- `docs/VERIFICATION.md` — scale table and the single-machine caveat
- `base verify base --run 2026-12-02-scale` → Pass (255 tests)

## Known limitation, recorded

Observe ingest ran at about **1,100 events/s**, so a 1M-event corpus takes 15 minutes. It is correct
(no drops, no duplicates) but slow for very large corpora. This is a v3.1 performance follow-up, not a
v3.0 release blocker, and it is written down rather than smoothed over.
