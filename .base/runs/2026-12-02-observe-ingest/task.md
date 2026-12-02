# Task — observe event store and ingest (W-0057)

## Request

Land the first Observe surface: hooks and runners write secret-free events to a spool, and
`base observe ingest` validates, redacts, de-duplicates, and commits them to the append-only store
defined by `base.event/v1`.

## Scope

- `src/observe/event.rs` — envelope, ten event types, closed attribute sets, canonical id.
- `src/observe/redact.rs` — path normalization, `<external>`, deny-glob drop, size cap.
- `src/observe/store.rs` — spool discovery, validation, de-duplication, date-partitioned append.
- `base observe ingest [--since <date>] [--json]` + SPEC §7 update (twenty verbs).
- Contract tests C1 (event round-trip/id) and C2 (redaction corpus) as unit/integration tests.

## Out of scope

- Metrics (`W-0058`), reporting (`W-0059`), attribution (`W-0060`), and `[observe]` config (`W-0061`).
  Redaction defaults to `[security].deny-read-paths`.

## Acceptance criteria

- An event written to `.base/observe/spool/<session>.jsonl` is committed to
  `.base/observe/events/<date>.jsonl` with a deterministic `sha256:` id.
- Paths outside the repo become `<external>`; events whose path matches a deny glob are dropped and
  counted; duplicate ids are ignored and counted.
- Unknown event types, unknown attribute keys, and missing required envelope fields are rejected,
  never coerced.
- `base observe ingest --json` reports counts; a second run is a no-op.
- Full gate green; SPEC tether still passes.
