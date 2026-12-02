---
id: W-0074
title: Runner protocol v1
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-3
---

# Runner protocol v1

## Acceptance Criteria

- [x] `base.runner/v1` descriptors parse from `.base/runners` with strict validation
- [x] Token substitution and the spawn environment contract include key scrubbing
- [x] NDJSON events validate against `base.event/v1` and runner exit codes map explicitly
- [x] A scripted fake runner proves the protocol without a model or network
- [x] Verifier green

## Evidence

- `src/run/descriptor.rs` — schema, name/file match, command, source/event-file pairing, heartbeat
  bounds, capability allowlist, env-variable names
- `src/run/protocol.rs` — allowlisted token substitution, `BASE_*` environment with
  `BASE_SIGNING_KEY`/`BASE_ATTEST_KEY` scrubbed, event parsing/validation, 0/10/20/30/40 mapping
- `tests/fixtures/runners/scripted.py` — fixed stream, exit-code scenarios
- `tests/runner_protocol.rs` — descriptor validation, real spawn, four valid events in order,
  scrubbed keys, unknown-token error, exit mapping
- `base verify base --run 2026-12-02-runner-protocol` → Pass (243 tests)

## Notes

Descriptors are read from `.base/runners/<name>.toml`; the authoritative
`[run.runners.<name>]` table lands with schema v4 (`W-0081`).
