# Task — run resume and idempotence (W-0078)

## Request

A crashed run must be resumable without losing or double-counting events: same run folder, appended
stream, deduplicated totals, and an explicit `BASE_RESUME=1` for the runner.

## Scope

- `base run resume <run> --budget <usd> [--runner <name>]` per CONTRACT §4.3.
- `BASE_RESUME=1` in the child environment; the runner appends.
- Deduplicate by event `id` when present, else by content hash, across the replayed and live streams.
- Replay prior events into the meter so spend and tokens count toward the new cap.
- Refuse to resume a completed or planned run.

## Acceptance criteria

- Crash (exit 30, one event), then resume completes with the repeated `run.start` counted once.
- The event file is appended (physical lines grow), while the receipt's event total is deduplicated.
- Total spend includes the replayed attempt.
- Resuming a completed run fails with a clear message.
- Verifier green.
