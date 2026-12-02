---
id: W-0062
title: Historical observe corpus
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Historical observe corpus

## Acceptance Criteria

- [x] A backfill script derives events only from retained artifacts with real timestamps and receipt digests
- [x] Work-item done events are dated by the commit that last touched the item file
- [x] No run start, cost, or approval-request events are fabricated
- [x] The corpus is ingested and a report over real data is retained as evidence
- [x] Metrics treat an empty cost series as inconclusive, not zero-cost

## The report

```text
verified_change_rate      0.0204  n=49
rework_rate               inconclusive (insufficient_n)  n=1
gate_block_rate           inconclusive (missing_input)   n=0
cost_per_shipped_change   inconclusive (missing_input)   n=1
time_to_green_hours       inconclusive (insufficient_n)  n=0
human_minutes_per_approval inconclusive (insufficient_n) n=0
diagnostics: self_asserted=0 orphan=0 items_without_evidence=48
```

That number is the finding: 48 of 49 done items have **no retained verifier receipt** bound to them.
The old runs kept prose evidence (`evidence/checks.md`), not structured receipts. The corpus is
honest about it rather than averaging it away.

## Evidence

- `scripts/observe_backfill.py` — 52 events (49 work.move, 1 verifier.result, 2 approval.decision);
  24 runs skipped because their result does not reference a work item
- `.base/observe/events/*.jsonl` — ingested corpus
- `.base/runs/2026-12-02-observe-corpus/evidence/report.{txt,json}`
- `base verify base --run 2026-12-02-observe-corpus` → Pass (211 tests)

## Contract finding

`approval.decision` was missing `receipt_sha256` from its closed attribute set, so receipt-bound
approvals were rejected at ingest. Fixed in the schema and CONTRACT §2.2 (rev 3, D-055), and the two
events re-ingested.
