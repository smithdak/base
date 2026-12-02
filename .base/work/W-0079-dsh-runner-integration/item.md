---
id: W-0079
title: DSH runner integration
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-3
---

# DSH runner integration

## Acceptance Criteria

- [x] A DSH runner descriptor and wrapper consume `base canon export`
- [x] The wrapper emits valid `base.event/v1` events and runs under `base run`
- [x] Live DSH invocation is gated and clearly reports when the CLI is unavailable
- [x] A probe run proves descriptor, canon export, protocol, and receipt wiring without a model
- [x] The live end-to-end delivery proof is recorded as unverified, not claimed

## Evidence

- `integrations/dsh/runner.toml` + `runner.py` — canon export/validation, probe and live modes
- `tests/dsh_runner.rs` — probe run completes with 3 valid events and `canon.json`; live mode exits
  30 with the reason recorded when `dsh` is absent
- `base verify base --run 2026-12-02-dsh-runner` → Pass (255 tests)

## Finding: closed attribute sets caught the adapter

The first wrapper emitted `mode`, `canon_sha256`, and `reason` on events. `base.event/v1` attributes
are closed, so the supervisor rejected the stream. The adapter now emits only declared attributes and
sends the reason to stderr.

## S5 is not proven

There is no `dsh` executable on PATH in this workspace; the harness runs from the Electron app. The
live model delivery proof (S5) therefore remains **unverified**. Probe mode proves the integration
surface only. The release gate must not treat this item as S5 evidence.
