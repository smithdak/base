---
id: W-0051
title: Close out v2.0 and cut the v3 integration baseline
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-0
---

# Close out v2.0 and cut the v3 integration baseline

## Acceptance Criteria

- [x] W-0049 closed with a human verdict and run evidence retained
- [ ] v3 branch builds green on all three operating systems — **inconclusive**: the branch is local;
      only the Windows-local gate has run (see `.base/runs/2026-12-02-v3-baseline/evidence/baseline.md`)
- [x] Baseline timings recorded for base verify base, cargo test, and base sync check

## Notes

Baseline committed at `9f06ebe`; timings and the CI gap are recorded in
`.base/runs/2026-12-02-v3-baseline/evidence/baseline.md`. The three-OS criterion closes when the
branch is pushed and the matrix runs, or when the owner accepts local-only proof for v3.0.
