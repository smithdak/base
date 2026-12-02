---
id: W-0088
title: Observe ingest batching
status: doing
verdict: pending
created: 2026-12-02
tags:
- v3.0.1
- performance
---

# Observe ingest batching

## Acceptance Criteria

- [x] Ingest buffers per partition and flushes in batches instead of opening the file per event
- [x] A 1M-event ingest completes in seconds, measured against the same harness
- [x] Redaction, dedupe, spool draining, and symlink guards still hold
- [x] Verifier green

## Evidence

- `src/observe/store.rs` — `BTreeMap<date, Vec<line>>` buffer, 10k-event flush, one `BufWriter` per
  partition, reparse probe once per flush
- `.base/runs/2026-12-02-observe-throughput/observe-200k.json` — 200,000 events in **1.487 s**
- `.base/runs/2026-12-02-observe-throughput/observe-1m.json` — 1,000,000 events in **10.605 s**,
  1,000,000 committed, 0 duplicates (v3.0.0: 904 s)
- `docs/VERIFICATION.md` and the changelog record both numbers and the batching cause
- Observe regressions (`observe_ingest`, `observe_audit`, `observe_prune`, `observe_e2e`) pass;
  `base verify base --run 2026-12-02-observe-throughput` → Pass (31 suites)

## Notes

A crash before a flush loses at most the buffered batch; the spool file is renamed only after the whole
file is processed, so recovery re-ingests it.
