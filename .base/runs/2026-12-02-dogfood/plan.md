# Plan

1. Claim W-0085; run `upgrade --check`, observe report, fleet scan.
2. Check installed + bundled packs; publish a pack to a temp index, verify with a generated key.
3. Run the DSH adapter in probe mode under a budget.
4. Record friction and evidence in `dogfood.md`; fix only trivial issues, backlog the rest.
5. Full verifier; commit; handoff.

## Material risks

- Fleet scanning a worktree directory may classify linked worktrees oddly; that is itself a finding.
- Publishing the v1 installed pack should fail; if it does, record the migration friction rather than
  bypassing it.
