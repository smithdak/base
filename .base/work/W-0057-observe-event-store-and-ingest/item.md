---
id: W-0057
title: Observe event store and ingest
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Observe event store and ingest

## Acceptance Criteria

- [x] `base.event/v1` envelope with ten closed attribute sets and deterministic sha256 id
- [x] Spool ingestion validates, redacts, de-duplicates, and appends to `.base/observe/events/<date>.jsonl`
- [x] Paths outside the repo collapse to `<external>`; deny-glob events are dropped and counted
- [x] `base observe ingest --json` reports counts; a second run is a no-op
- [x] Contract tests C1 and C2 pass; SPEC tether updated for twenty verbs

## Evidence

- `src/observe/{event,redact,store}.rs` + `src/commands/observe.rs`
- Unit: id vectors, closed attrs, required envelope, external/denied/size redaction, ingest dedupe
- Integration: `tests/observe_ingest.rs` drives the real binary against a temp project
- `base verify base --run 2026-12-02-observe-ingest` → Pass (195 tests)
- Evidence: `.base/runs/2026-12-02-observe-ingest/evidence/verifications/`

## Notes

The `.env` drop is exercised with an explicit `[security] deny-read-paths` in the test so it does not
depend on a hidden default. Metrics, reporting, and `[observe]` config remain `W-0058`–`W-0061`.
