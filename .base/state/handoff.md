---
work-item: W-0084
run: 2026-12-02-release-rc
---

# Handoff

**State:** `W-0084` is in `review`. The release candidate is prepared and **deliberately untagged**.
The machine gate blocks only on S5.

## Landed this round

- `scripts/release_check.py` — S1–S10 with blocking/non-blocking classification and a JSON report.
- `.base/runs/2026-12-02-release-rc/release.json` — `release-blocked`, blockers `["S5"]`; every other
  gate passes or is explicitly a warning.
- `action.yml` — `latest` resolves `v[23].*`; v3 tags accepted.
- `docs/RELEASE.md` — matrix, the live-proof procedure (a marker plus a completed receipt), tag
  steps, and why the tag is absent.
- Verifier Pass (262 tests).

## The one open gate

**S5**: no `dsh` executable exists on PATH here. `docs/RELEASE.md` explains exactly how to attach a
live run (`.base/runs/<slug>/dsh-live.json` + completed `run.json`) and re-run the gate.

## Next action

- With a DSH CLI: attach the live proof, rerun `python scripts/release_check.py --strict-clean`, bump
  `Cargo.toml` to 3.0.0, tag `v3.0.0`, then start `W-0085` dogfood.
- Without it: `W-0085` cannot start, and the objective "deliver v3.0.0" remains blocked at G5.

## Still open

`W-0052`/`W-0053` native Linux CI (mutation/fuzz), live GitHub fleet, low-risk stage-gate
auto-approval, registry symlink residual.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
