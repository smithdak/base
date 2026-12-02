# Task — observe metrics engine (W-0058)

## Request

Turn `base.event/v1` events into the six `base.metrics/v1` descriptors defined by CONTRACT §3: the
numbers that answer whether agent-assisted delivery worked, and honest `inconclusive` when the
evidence cannot support a value.

## Scope

- `src/observe/metrics.rs`: windowed computation over the event store, grouped descriptors, and
  diagnostics.
- Receipt binding: `verifier.result` and `approval.decision` count only when their `receipt_sha256`
  matches a retained receipt under `.base/runs/`; otherwise they are `self_asserted` and excluded.
- Definitions: `verified_change_rate`, `rework_rate`, `gate_block_rate`, `cost_per_shipped_change`,
  `time_to_green_hours`, `human_minutes_per_approval`.
- Unit tests with synthetic event vectors for every metric, threshold, and window boundary.

## Out of scope

- `base observe report` rendering (W-0059) and attribution (W-0060).

## Acceptance criteria

- Every descriptor carries `schema`, `id`, `unit`, `window`, `status`, `n`, `formula`, `inputs`, and
  a `reason` when `inconclusive`.
- `n < 5` → `inconclusive/insufficient_n` for rate, time, and approval metrics.
- Unsigned metric-bearing events never move a value; they are counted in diagnostics.
- Grouped `gate_block_rate` emits one descriptor per `rule_id`.
- Tests pass; verifier green.
