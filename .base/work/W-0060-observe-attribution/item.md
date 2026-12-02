---
id: W-0060
title: Observe attribution
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-1
---

# Observe attribution

## Acceptance Criteria

- [x] `base observe attribution` reports rule denials, always-on vs scoped, token cost, and tokens per deny
- [x] Skills report token cost and an explicit `not-instrumented` usage status
- [x] `--rule` filters to one rule; `--json` emits a typed report
- [x] Unit tests cover ROI math, zero-denial, and filtering
- [x] SPEC and README observe alternation updated; tether green

## Evidence

- `src/observe/attribution.rs` — `base.attribution/v1`, rule/skill rows, `--rule` validation
- `tests/observe_attribution.rs` — runs against this repository's composed canon
- `base verify base --run 2026-12-02-attribution` → Pass (208 tests)

## Finding: read commands took an exclusive lock

The first verifier run failed because `base observe` acquired the project **exclusive** lock for
every subcommand, including read-only `report` and `attribution`, which collided with concurrent
readers. Fixed in the dispatcher: `ingest` is exclusive, `report`/`attribution` are shared. The
failed receipt (`base-20261202T164627…`) is retained next to the passing one
(`base-20261202T164801…`) — the history should show the failure, not hide it.
