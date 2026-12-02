---
work-item: W-0055
run: 2026-12-02-v3-contract
---

# Handoff

**State:** `W-0055` (v3 contract) is complete in substance — contract rev 2, SPEC delta, D-049–D-054,
and the G1 approval request are written. It is **waiting on the human G1 decision**; the item stays
`doing` until the gate is recorded. `W-0050` remains in review.

## G1 request

`.base/runs/2026-12-02-v3-contract/approvals/contract-freeze.md.request`

Frozen digests (also in the request file):

- `docs/v3/CONTRACT.md` — `sha256:83b7720f…8d1356`
- `docs/v3/SPEC-DELTA.md` — `sha256:d47bb386…52c525`
- `docs/DECISIONS.md` — `sha256:786c87fa…dc0201`

An independent review of rev 1 found 7 blockers and 5 major defects; rev 2 resolves all twelve
(D-054). Nothing fans out on product code until G1 is recorded.

## While G1 is pending (allowed pre-freeze work)

1. `W-0052` mutation testing + coverage gates — `v3-verify` worktree.
2. `W-0053` hook fuzzing + bypass corpus — `v3-verify`, with the red team.
3. `W-0054` adapter conformance fixtures — `v3-verify` / `v3-platform`.

These are verification-infrastructure items and do not depend on the contract.

## After G1

`W-0056` DSH runtime adapter (contract §1 and C7/C8), then Phase 1 Observe.

## Still open

- `W-0049` needs a human `pass|fail` verdict (blocks `W-0051` close-out).
- Six squad worktrees are at the Phase 0 commit; merge `v3` before branching work.

Resume with `base state context`, `base work board`, `git log --oneline -3`.
