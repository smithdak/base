# Plan

1. Add `prune(project_root, cutoff, dry_run)` to `src/observe/store.rs`: compute the plan, then apply.
2. Treat event files as `YYYY-MM-DD.jsonl` partitions; delete only `date < cutoff`.
3. Write a receipt under `.base/observe/prune/` for dry-run and real runs.
4. Wire `ObserveCommand::Prune` with the 90-day default and an exclusive lock.
5. Unit tests + SPEC/README update + full gate.

## Material risks

- Deleting a partition that is still open for today's appends: the cutoff comparison is strict, so
  today always survives.
- A partial delete (crash mid-loop) leaves some old partitions; the next run converges because the
  plan is recomputed from disk, and the receipt names what was actually removed.
