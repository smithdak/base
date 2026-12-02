---
id: W-0064
title: Fleet model and transport
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Fleet model and transport

## Acceptance Criteria

- [x] A typed `FleetSnapshot` carries per-repo posture: schema, targets, packs, lock presence, status
- [x] Offline directory source scans fixture repos without network
- [x] GitHub transport lists paginated repos and reads `base.toml`, with explicit auth errors
- [x] `base fleet scan` emits the snapshot with summary counts and source
- [x] A fixture of governed, unmanaged, and legacy repos produces the expected summary

## Evidence

- `src/fleet/{model,source,scan}.rs` — `base.fleet/v1`, `OfflineSource`, `GhSource`, posture parse
- `tests/fleet_scan.rs` — governed/legacy/unmanaged summary; missing `gh` is an explicit error
- `base verify base --run 2026-12-02-fleet-model` → Pass (216 tests)

## Notes

Live GitHub calls are implemented but unverified locally (no org token); the offline source drives the
same scan path, and the live path fails loudly rather than reporting an empty organization. Tokens
live in the user's `gh` environment and are never written by Base.
