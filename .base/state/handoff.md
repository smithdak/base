---
work-item: W-0060
run: 2026-12-02-attribution
---

# Handoff

**State:** `W-0057`–`W-0060` are in `review`. Observe now covers ingest, metrics, report, and
attribution. `W-0052` awaits native-Linux CI; `W-0054` is 2/3; `W-0056` owes the DSH bundle.

## Landed this round

- `base observe attribution [--rule] [--json]` — `base.attribution/v1`: rule scope, token estimate,
  denial count, denies-per-100, tokens-per-deny; skills report `not-instrumented` usage.
- Lock fix: `ingest` exclusive, `report`/`attribution` shared (the first verifier run caught the
  collision; both receipts are retained).
- Verifier Pass (208 tests).

## Next action

1. `W-0061` — `[observe]` config, retention via explicit `base observe prune`, redact-path overrides.
2. `W-0062` — convert the 20 historical runs into a corpus and produce the first real outcome report.
3. `W-0063` — E2E on this repo + synthetic fleet, human-agreement study, then request G2.

Reminders: `.\target\debug\base.exe`; mutation/fuzz belong to native Linux CI.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
