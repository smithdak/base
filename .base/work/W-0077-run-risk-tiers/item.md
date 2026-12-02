---
id: W-0077
title: Run risk tiers
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-3
---

# Run risk tiers

## Acceptance Criteria

- [x] A run-tiers policy maps path globs to low and high risk with high precedence
- [x] `run start` records tier, matched paths, and policy digest
- [x] A high-risk start is refused unless `--allow-high-risk` is set
- [x] Unknown scope defaults to medium, never low
- [x] Unit and integration tests cover the policy and guard

## Evidence

- `src/run/risk.rs` — `base.run.tiers/v1`, glob validation, high-precedence tiering
- `src/run/supervisor.rs` — start guard and receipt fields (`risk_tier`, `risk_paths`,
  `risk_policy_sha256`)
- `tests/run_risk.rs` — refusal names the path; override succeeds and records `high`; docs path
  records `low`; no path records `medium`
- `base verify base --run 2026-12-02-run-risk` → Pass (251 tests)

## Deferred, not done

Auto-approval of low-risk **stage gates** is not wired. It requires the gate supervisor that watches
verifier results during a run; until it exists, Base never writes an approval artifact
automatically. The contract rule (low tier + passing verifier + stage gate only, never a `done`
verdict) is recorded in CONTRACT §6 and awaits that slice.
