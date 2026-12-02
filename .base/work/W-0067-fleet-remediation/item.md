---
id: W-0067
title: Fleet remediation
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Fleet remediation

## Acceptance Criteria

- [x] Remediation plans are derived from the latest snapshot with per-repo action and command
- [x] Plan mode mutates nothing and writes a receipt
- [x] Apply upgrades legacy offline checkouts, capped by `--max-prs`, and records per-repo outcomes
- [x] Apply without an offline source is an explicit error, not a silent no-op
- [x] A fixture proves plan then apply upgrades a v2 repo to v3

## Evidence

- `src/fleet/remediate.rs` — findings, capped apply via the current binary, receipts
- `tests/fleet_remediate.rs` — plan leaves v2 untouched; apply upgrades one of two legacy repos
  under a cap of 1 and records the skip; missing `--offline` errors with the reason
- `base verify base --run 2026-12-02-fleet-remediate` → Pass (224 tests)

## Notes

Only `upgrade` is automated. `adopt` (unmanaged) and `investigate` (error) are recorded as manual
actions and do not consume the cap. GitHub PR campaigns are explicitly out of scope for this slice:
`--apply` requires `--offline` checkouts and says so.
