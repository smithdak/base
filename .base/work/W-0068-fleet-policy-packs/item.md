---
id: W-0068
title: Fleet policy packs
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Fleet policy packs

## Acceptance Criteria

- [x] A versioned org policy file declares min schema, required targets, and required packs
- [x] `fleet policy check` reports per-repo violations and records the policy digest
- [x] `fleet policy rollout` emits an actionable plan and a receipt without mutating repos
- [x] A pack id mismatch is an explicit error
- [x] Fixture proves compliant and non-compliant repos are classified correctly

## Evidence

- `src/fleet/policy.rs` — `base.fleet.policy/v1`, digest-bound report, plan-only rollout
- `tests/fleet_policy.rs` — 5 repos classified (`1` compliant / `4` non-compliant), each violation
  named; rollout carries upgrade/configure/adopt/onboard and leaves bytes untouched; pack mismatch fails
- `base verify base --run 2026-12-02-fleet-policy` → Pass (226 tests)

## Notes

The policy digest covers the exact file bytes, so a check is bound to one policy revision. Rollout is
plan-only in this slice; applying org-wide changes stays with the remediation/App work.
