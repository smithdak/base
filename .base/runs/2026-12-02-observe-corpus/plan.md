# Plan

1. Fix the metrics engine: an empty `cost.tick` series is `inconclusive/missing_input`, never zero.
2. Write `scripts/observe_backfill.py`:
   - verifier receipts → `verifier.result` (digest-bound, `finished_at`);
   - approval markdown → `approval.decision` (digest-bound, `at:`, actor human);
   - done items → `work.move` (last git commit timestamp touching `item.md`);
   - run → work-item link via the first `W-NNNN` in `result.md`; skip when absent.
3. Run the backfill, ingest the spool, and render a report with an explicit window.
4. Retain the generated spool summary, ingest counts, and report as evidence.
5. Full gate + commit.

## Material risks

- Backfill precision: commit timestamps are real but coarse; document the approximation.
- Over-claiming: receipts prove checks ran, not that the change was good. The report says so.
