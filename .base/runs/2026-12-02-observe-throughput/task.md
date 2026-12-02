# Task — observe ingest batching (W-0088)

## Request

The 1M-event ingest took 904 s (~1,100 events/s) because every event opened, appended, and closed the
partition file. Batch per partition.

## Scope

- Buffer serialized events by date; flush every 10,000 events and at the end.
- One `BufWriter` open/append/close per date per flush.
- Move the symlink/reparse probe to the flush boundary (once per date, not per event).

## Acceptance criteria

- 1M synthetic events ingest correctly (committed == events, duplicates == 0).
- Measured against the same `scripts/scale_check.py` harness: old 904 s.
- Existing redaction, dedupe, spool-drain, and reparse tests stay green.
- Verifier green.
