---
id: W-0061
title: Observe retention and prune
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Observe retention and prune

## Acceptance Criteria

- [x] `base observe prune` deletes event partitions older than the cutoff and never newer ones
- [x] Default retention is 90 UTC days; `--before` overrides it
- [x] `--dry-run` lists deletions without touching disk
- [x] Every prune writes a receipt with the cutoff and deleted files
- [x] Unit tests cover cutoff, dry-run, receipt, and an empty store

## Evidence

- `src/observe/store.rs` — `PruneReport`, `prune`, three unit tests
- `tests/observe_prune.rs` — dry-run then real, cutoff partition survives
- `base verify base --run 2026-12-02-observe-prune` → Pass (211 tests)

## Notes

`[observe]` config (`enabled`, `retention-days`, `pricing`) is schema v4 per CONTRACT §6 and lands
with `W-0082`; this slice keeps the default explicit (90 days) and CLI-driven. Rollups follow the
same strict-month rule, so a mid-month cutoff never deletes the month it belongs to.
