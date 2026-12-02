---
id: W-0081
title: Schema v4 migration
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-4
---

# Schema v4 migration

## Acceptance Criteria

- [x] Config v4 parses observe, fleet, run, budget, and registry tables with strict keys
- [x] `upgrade --to 4` is atomic and idempotent
- [x] Upgrade rewrites requires-base and writes `observe enabled=false` without enabling fleet or run
- [x] Unsupported targets and downgrades are refused
- [x] Pricing, risk tiers, and budget tables round-trip

## Evidence

- `src/config.rs` — v4 structs, version 4 accepted, intent view extended so tables survive `save`
- `src/commands/upgrade.rs` — `--to <3|4>`, v4 requirement rewrite, observe opt-out, refusal paths
- `src/config.rs` unit test — full v4 document parses; unknown `[run]` key rejected
- `tests/schema_v4.rs` — upgrade writes v4/requires-base/`enabled = false`, no `[fleet]`/`[run]`,
  second run `already_upgraded`, `--to 5` and downgrade fail
- `base verify base --run 2026-12-02-schema-v4` → Pass (258 tests)

## Deferred with a reason

Consuming `[run].default-runner` and `[budget]` in `base run` waits for the 3.0.0 bump. v4's
`requires-base = ">=3.0.0, <4.0.0"` cannot be satisfied by this 2.0.0 development binary, and rewriting
it to fit would violate the frozen contract.
