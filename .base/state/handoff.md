---
work-item: W-0081
run: 2026-12-02-schema-v4
---

# Handoff

**State:** `W-0081` (schema v4) is implemented. Next: adversarial audit #2, docs, then release — which
remains blocked by unverified S5.

## Landed this round

- Config v4 tables (`observe` + pricing, `fleet`, `run` + runners/risk-tiers, `budget`, `registry`)
  with `deny_unknown_fields` and round-tripping through the intent view.
- `base upgrade --to 4`: atomic, idempotent, rewrites `requires-base` to `>=3.0.0, <4.0.0`, writes
  `[observe] enabled = false`, never enables fleet or run.
- Verifier Pass (258 tests).

## Deferred with a reason

`[run].default-runner` and `[budget]` consumption in `base run` waits for the 3.0.0 version bump
(`W-0084`); v4's contract requirement is intentionally incompatible with this 2.0.0 dev binary.

## Next action

1. `W-0082` — adversarial audit #2 across the full surface (red-team the new verbs, sealed packs,
   registry trust, run supervisor, redaction).
2. `W-0083` docs/changelog; `W-0084` release (blocked by S5); `W-0085` dogfood.
3. Still open: `W-0052`/`W-0053` native Linux CI; live GitHub unverified; low-risk auto-approval
   deferred; observe ingest throughput follow-up.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git log --oneline -3`.
