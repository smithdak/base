# Handoff — Base v3.0 program

**State:** `W-0050` (program charter) is in `review`; `W-0051`–`W-0056` are `todo`. Phase 0 is open.
`v3` integration branch and six squad worktrees exist, all at the Phase 0 commit.

## Where things are

- Program plan: `.base/runs/2026-12-02-base-v3-program/plan.md` (approved at G0, ceiling $750–900)
- Swarm protocol: `.base/runs/2026-12-02-base-v3-program/swarm.md`
- Gate record: `.base/runs/2026-12-02-base-v3-program/approvals/plan-approval.md`
- Worktrees: `.agents/worktrees/v3-{observe,fleet,registry,runtime,platform,verify}`

## Next actions, in order

1. **W-0055 — v3 contract (G1 blocker).** Draft `docs/v3/CONTRACT.md` (event, metrics, runner,
   registry, config v4, adapter classes), the `docs/SPEC.md` v3 delta, and ADRs D-049–D-053. Split
   `src/config.rs` into section modules with the 177 tests green. Nothing fans out before G1.
2. **W-0052 / W-0053 / W-0054 — verification infrastructure.** Independent of the contract; can run
   in parallel on the `v3-verify` worktree.
3. **W-0056 — DSH runtime adapter spike.** Discover DSH's documented surfaces, spike
   `base canon export --json` consumption. `v3-platform` worktree.
4. **W-0051 — close-out.** Needs a human verdict on `W-0049`, baseline timings, and a three-OS
   build check.

## Conditions to respect

- No product code before G1 contract freeze except the config split and the verification harness.
- Every item: claim on the board, run folder with plan + evidence, independent reviewer verdict.
- `W-0049` still needs its human `pass|fail` verdict.
- No external fleet: outcome work is repository-local (this repo + synthetic fixtures) and labelled
  as such.

## Safe resume command

```console
base state context
base work board
git -C . checkout v3 && git log --oneline -3
```
