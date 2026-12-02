---
id: W-0087
title: 'v3.0.1 hardening: reparse and pack compatibility'
status: review
verdict: pending
created: 2026-12-02
tags:
- v3.0.1
- security
---

# v3.0.1 hardening: reparse and pack compatibility

## Acceptance Criteria

- [x] Registry vendor/verify/lock refuse symlink or junction control-plane paths
- [x] `pack check` and `adopt` reject a pack whose `requires-base` excludes the running binary
- [x] Regression tests cover both guards
- [x] Verifier green

## Evidence

- `src/registry.rs` — `reject_reparse` guards on `.base/registry`, its index, and `index.lock`
- `src/pack.rs` — `ensure_runtime_compatible`; called by `pack check` and `adopt`
- `tests/hardening.rs` — junction/symlink rejection (skips when the OS refuses creation) and a
  sealed `>=99` pack rejected by both commands
- `docs/REGISTRY.md` residual section updated; `CHANGELOG.md` Unreleased security entry
- `base verify base --run 2026-12-02-hardening` → Pass (up to 31 suites)

## Not covered

`registry publish --index <dir>` writes to a caller-chosen directory and is not reparse-checked; that
target is outside the repo-controlled control plane.
