---
work-item: W-0062
run: 2026-12-02-observe-corpus
---

# Handoff

**State:** `W-0057`–`W-0062` are in `review`. The Observe layer is complete and has a real corpus.
`W-0052` awaits native-Linux CI; `W-0054` is 2/3; `W-0056` owes the DSH bundle.

## The corpus finding

`verified_change_rate = 0.0204`, `n=49`, `items_without_evidence=48`. Only one historical run kept a
structured verifier receipt bound to a work item; the rest kept prose. This is the honest baseline,
not a process verdict — it is exactly the gap G2 must interpret.

## Next action

1. `W-0063` — E2E on this repo plus synthetic fixture repos; a 20-change human-agreement study;
   then request **G2** with the report, the agreement result, and the corpus limitations.
2. Phase 2 afterwards: Fleet (`W-0064`+) and Registry (`W-0070`+).
3. `[observe]` config remains `W-0082` (schema v4).

Reminders: `.\target\debug\base.exe`; mutation/fuzz belong to native Linux CI; the spool is
git-ignored, event partitions are committed.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
