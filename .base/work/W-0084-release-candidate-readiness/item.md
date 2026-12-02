---
id: W-0084
title: Release candidate readiness
status: doing
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-4
---

# Release candidate readiness

## Acceptance Criteria

- [x] A release check script evaluates S1–S10 and refuses a release while S5 is unproven
- [x] The check records evidence in a run folder and exits non-zero on blocking gaps
- [x] `action.yml` can resolve a v3 release without breaking v2 today
- [x] `docs/RELEASE.md` documents the gate, the RC status, and how to attach the live DSH proof
- [x] No tag is created and `Cargo.toml` version is unchanged

## Evidence

- `scripts/release_check.py` — S1–S10; `release.json` reports `release-blocked`, blockers `["S5"]`
- `.base/runs/2026-12-02-release-rc/release.json` — S1/S2/S3/S6/S7/S8 pass, S5 fail, S4/S9 warn,
  S10 configured
- `action.yml` — `latest` resolves `v[23].*`; v3 tag accepted
- `docs/RELEASE.md` — matrix, live-proof procedure (marker + completed receipt), tag steps, and the
  statement that the tag is deliberately absent
- `base verify base --run 2026-12-02-release-rc` → Pass (262 tests)

## Not done, by decision

No `v3.0.0` tag, no Cargo version bump, no release notes claiming S5. The user chose "prepare RC, do
not tag" at G5.

## S5 harness (added after the first gate run)

- The installed DSH **does** expose `dsh headless --json`; the original "no CLI" conclusion was wrong.
- `integrations/dsh/runner.py` live mode invokes headless mode (direct Electron entry when the
  launcher is a `.cmd` shim) and parses its `final` event.
- `scripts/dsh_live_proof.py` runs a real, budgeted delivery in a throwaway project, verifies
  `base-e2e.txt`, copies the run into `.base/runs/<slug>/`, and writes `dsh-live.json`.
- **S5 proven 2026-12-02**: run `2026-12-02-w-0001` completed (exit 0, 3 events, $5 cap) and delivered
  `base-e2e.txt` containing `BASE_DSH_E2E`; evidence retained in
  `.base/runs/2026-12-02-w-0001/` (`run.json`, `session.jsonl`, `dsh.jsonl`, `dsh-live.json`).
- `scripts/release_check.py` now reports **`ready`** with no blocking failures.

## Release cut (2026-12-02)

- Tag `v3.0.0` created locally (not pushed).
- `Cargo.toml` 3.0.0; default `requires-base` `">=3.0.0, <4.0.0"`; compatibility tests and
  conformance goldens updated; repository migrated and re-synced.
- Final `release_check.py --strict-clean`: `ready`, `tagged: true`, blocking failures `[]`, S1–S8
  pass, S4 pass, S10 configured.
- S5 evidence: `.base/runs/2026-12-02-w-0001/`.