---
work-item: W-0077
run: 2026-12-02-run-risk
---

# Handoff

**State:** `W-0077` is in `review`. Runs now classify risk and refuse high-risk starts without an
override. Next: resume, then the DSH end-to-end.

## Landed this round

- `.base/run-tiers.toml` (`base.run.tiers/v1`) with low/high globs, high precedence, and a policy
  digest recorded on the receipt.
- `run start --risk-path <path>... --allow-high-risk`: high-risk paths refuse the start naming the
  paths; unknown scope is medium, never low.
- Verifier Pass (251 tests).

## Explicitly deferred

Auto-approval of low-risk stage gates is **not** implemented. It needs the gate supervisor that
watches verifier results mid-run. Until that lands, Base never writes an approval artifact
automatically, and a `done` verdict remains human-only.

## Next action

1. `W-0078` — resume: `BASE_RESUME=1`, event-id idempotence, abort-then-resume receipt; this is the
   natural home for the gate supervisor and the deferred auto-approval rule.
2. `W-0079` — DSH end-to-end: real DSH runner descriptor, canonical export consumption, one
   work-item delivery proof.
3. Still open: `W-0052`/`W-0053` native Linux CI; `W-0056` DSH bundle; live GitHub unverified.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
