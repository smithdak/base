# Task — historical observe corpus (W-0062)

## Request

Build the first real outcome corpus from the 20 retained runs, their verifier receipts and
approvals, and the work-item ledger — then ingest it and produce the first report over actual data.

## Rules of evidence

- `verifier.result` events come from retained receipts; `receipt_sha256` is the digest of that file,
  so the metric engine binds them.
- `approval.decision` events come from approval markdown with a real `at:` timestamp.
- `work.move` to `done` comes from `item.md` frontmatter, dated by the last commit that touched the
  item file.
- No `run.start`, `cost.tick`, or `approval.request` events are invented: their absence must show up
  as `inconclusive`, not as zero.
- Runs with no work-item reference produce no metric-bearing events; they are counted as skipped.

## Deliverable

- `scripts/observe_backfill.py` (documented, repeatable, idempotent through ingest de-duplication).
- Spool → `base observe ingest` → `base observe report` output retained under the run folder.

## Acceptance criteria

- The report over the corpus is produced and retained.
- Every emitted asset traces to a file that exists in `.base/runs/` or `.base/work/`.
- The empty-cost series is `inconclusive`, not `0.0`.
- Verifier green.
