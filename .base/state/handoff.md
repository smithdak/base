---
work-item: W-0050
run: 2026-12-02-base-v3-program
---

# Handoff

**State:** `W-0050` (program charter) is in `review`; `W-0051`–`W-0056` are `todo`. Phase 0 is open.
`v3` integration branch and six squad worktrees exist, all fast-forwarded to the Phase 0 commit.

## Where things are

- Program plan: `.base/runs/2026-12-02-base-v3-program/plan.md` (approved at G0, ceiling $750–900)
- Swarm protocol: `.base/runs/2026-12-02-base-v3-program/swarm.md`
- Gate record: `.base/runs/2026-12-02-base-v3-program/approvals/plan-approval.md`
- Worktrees: `.agents/worktrees/v3-{observe,fleet,registry,runtime,platform,verify}`

## Conditions to respect

- No product code before the G1 contract freeze, except the config split and verification harness.
- Every item: claim on the board, run folder with plan + evidence, independent reviewer verdict.
- `W-0049` still needs its human `pass|fail` verdict.
- No external fleet: outcome work is repository-local (this repo + synthetic fixtures), labelled as
  such.

## Next action

1. **W-0055 — v3 contract (G1 blocker).** Draft `docs/v3/CONTRACT.md` (event, metrics, runner,
   registry, config v4, adapter classes), the `docs/SPEC.md` v3 delta, and ADRs D-049–D-053. Split
   `src/config.rs` into section modules with all 177 tests green. Nothing fans out before G1.
2. In parallel, on `v3-verify`: `W-0052` mutation/coverage gates, `W-0053` hook fuzzing, `W-0054`
   conformance fixtures.
3. On `v3-platform`: `W-0056` DSH surface discovery and `base canon export --json` spike.
4. `W-0051` close-out once the owner records the `W-0049` verdict.

Resume with `base state context`, `base work board`, `git -C . log --oneline -3`.
