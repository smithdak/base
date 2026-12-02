---
id: W-0058
title: Observe metrics engine
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Observe metrics engine

## Acceptance Criteria

- [x] Six `base.metrics/v1` definitions with windows, grouping, and `inconclusive` reasons
- [x] Verified-change and rework count only receipt-bound verifier results; unsigned events are `self_asserted`
- [x] Cost is `inconclusive/pricing_unknown` without pricing; human-minutes excludes approvals over 24h
- [x] Diagnostics report self-asserted and orphan events
- [x] Unit tests cover every metric, threshold, and window boundary

## Evidence

- `src/observe/metrics.rs` — `EvidenceIndex`, `load_events`, `compute`, eight unit tests
- `base verify base --run 2026-12-02-metrics` → Pass (204 tests)
- Evidence: `.base/runs/2026-12-02-metrics/evidence/verifications/`

## Notes

Descriptors are computed but not yet rendered: `W-0059` adds `base observe report`. Receipt binding
checks that `receipt_sha256` names a retained artifact under `.base/runs/`; cryptographic
verification of that artifact remains `base log --verify`'s job.
