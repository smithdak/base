---
id: W-0071
title: Registry index and offline verify
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Registry index and offline verify

## Acceptance Criteria

- [x] A versioned `index.json` schema is parsed and validated
- [x] `index --from` vendors an index and records the source commit
- [x] `index --verify` checks pack digests and `requires-base` offline
- [x] Anti-rollback rejects a lower version and same-version different bytes, while same bytes is idempotent
- [x] DSSE verification runs when a signature and trusted keys are present

## Evidence

- `src/registry.rs` — `base.registry/v1`, vendoring with commit, digest/compat/signature verification, lock
- `tests/registry_index.rs` — vendor → verify; tamper fails with digest mismatch; same-version mutation
  rejected; lock-ahead rollback rejected; incompatible `requires-base` rejected
- `base verify base --run 2026-12-02-registry-index` → Pass (235 tests)

## Honest limit

The DSSE path is implemented against the existing envelope verifier but is not exercised by a fixture:
no index is signed yet, because publishing (`W-0072`) owns signing. Unsigned is reported as
`unsigned`, never as verified.
