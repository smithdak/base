---
work-item: W-0080
run: 2026-12-02-scale
---

# Handoff

**State:** `W-0080` is in `review`. Scale is measured on the release binary. Next: schema v4.

## Landed this round

- `scripts/scale_check.py` — repeatable fleet/observe/sync scale harness with hard assertions.
- Results in `.base/runs/2026-12-02-scale/scale.json`:
  - fleet 1,000 repos: cold 1.0 s, warm 0.11 s, 0 errors, 1,000 cache hits
  - observe 1M events: 904 s, 1M committed, 0 duplicates
  - sync: second run wrote 0 files; mtime unchanged
- `docs/VERIFICATION.md` records the table and the single-machine caveat.
- Verifier Pass (255 tests).

## Known limitation

Observe ingest is ~1,100 events/s. Correct but slow at 1M scale; recorded as a v3.1 follow-up.

## Next action

1. `W-0081` — schema v4 migration (`base upgrade --to 4`) + compat fixtures: `[observe]`/`[fleet]`/`[run]`/
   `[registry]`/`[budget]` tables, config v4 read paths.
2. `W-0082` adversarial audit #2; `W-0083` docs; `W-0084` release (**blocked by unverified S5**);
   `W-0085` dogfood.
3. Still open: `W-0052`/`W-0053` native Linux CI; live GitHub unverified; low-risk auto-approval deferred.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
