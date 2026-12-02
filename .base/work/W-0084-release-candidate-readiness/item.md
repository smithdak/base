---
id: W-0084
title: Release candidate readiness
status: review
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
