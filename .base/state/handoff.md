---
work-item: W-0075
run: 2026-12-02-run-start
---

# Handoff

**State:** `W-0075` is in `review`. `base run` can start a runner under a required budget cap and
record a receipt. Next: enforce the budget.

## Landed this round

- `base run start/status/abort`; run folder `.base/runs/<date>-<item>/` with `run.json` + session
  events; non-completed starts exit non-zero with the runner's stderr reason.
- Windows path portability fix for runner tokens.
- Verifier Pass (246 tests).

## Next action

1. `W-0076` — budget enforcement and cost meter: read `cost.tick` events while the runner streams,
   abort on breach, write an abort receipt; this requires the streaming supervisor rather than the
   current blocking wait.
2. `W-0077` risk tiers; `W-0078` resume; `W-0079` DSH end-to-end.
3. Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
