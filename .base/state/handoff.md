---
work-item: W-0089
run: 2026-12-03-live-proof
---

# Handoff

**State:** v3.0.1 is released and pushed. The release chain (`W-0079`–`W-0088`) now has human `pass`
verdicts. Live fleet proof is captured; a scoped Linux mutation run is in progress.

## Landed this round

- Release verdicts recorded for `W-0079`–`W-0088`.
- Live fleet scans: `rezidnt` (2 repos, warm cache 2 hits) and `twofold-lab` (1 repo), 0 errors;
  `fleet report` rendered. Evidence in `.base/runs/2026-12-03-live-proof/`.
- Mutation workflow dispatch is blocked (workflow absent from default branch); scoped WSL mutation of
  `src/capability.rs` (25 mutants) started instead.
- Fuzz has no harness to dispatch; `W-0053` needs a target written.

## Next action

1. When the WSL mutation run finishes, compute the score with `scripts/mutation_gate.py` and record
   it in `proof.md`; keep `W-0052` open unless the full four-file gate runs.
2. Commit the live-proof evidence and update the item.
3. Remaining external decision: whether to merge the v3 workflow files to `main` so CI dispatch works.

Resume with `.\target\debug\base.exe state context`, `base work board`, `git describe`.
