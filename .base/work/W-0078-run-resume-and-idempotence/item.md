---
id: W-0078
title: Run resume and idempotence
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-3
---

# Run resume and idempotence

## Acceptance Criteria

- [x] `run resume` reuses the run folder and appends events
- [x] `BASE_RESUME=1` is exported and the runner appends instead of truncating
- [x] Verifier total deduplicates replayed events by id or content hash
- [x] Resuming a completed run is refused
- [x] Cost and event totals survive a replay

## Evidence

- `src/run/supervisor.rs` — `resume`, shared `attempt`, replay into the meter, offset continuation,
  dedupe via `Meter.seen`, CRLF normalization
- `src/run/protocol.rs` — `RunContext.resume` → `BASE_RESUME`
- `tests/run_resume.rs` — crash (exit 30, 1 event) → resume with an override runner → `completed`,
  `resumed: true`, 4 deduplicated events, 5 physical lines (append proven), second resume refused
- `base verify base --run 2026-12-02-run-resume` → Pass (253 tests)

## Finding: CRLF broke dedupe

Python on Windows writes `\r\n`; the replayed line (read via `lines()`) lost `\r` while the live line
kept it, so the same event hashed differently. The reader now trims `\r`.
