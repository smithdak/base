# Plan

1. Run three parallel auditors (packs/registry, run supervisor, observe/redaction/upgrade).
2. Triage findings: reproduce high/critical claims with the real binary in temp projects.
3. Fix confirmed highs, add regression tests; dismiss the rest with reasons.
4. Write `audit.md` in the run folder; full gate; commit.

## Material risks

- Auditors may report plausible but false findings; nothing is accepted without a reproduction.
- Fixes must not weaken the frozen contract (e.g., never auto-approve, never widen caps).
