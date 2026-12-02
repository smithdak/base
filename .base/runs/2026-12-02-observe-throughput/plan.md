# Plan

1. Replace per-event `append_event` with a `BTreeMap<date, Vec<line>>` buffer.
2. Flush every 10k events and at end; `BufWriter` per partition.
3. Probe the events dir/file once per flush.
4. Run the harness at 200k and 1M; update `docs/VERIFICATION.md` and the changelog.
5. Full verifier; commit.

## Material risks

- Buffering 10k events is bounded (~3 MB); 1M events never sit in memory at once.
- A crash before flush loses the buffered batch; the spool file is renamed only after the whole file
  is processed, so recovery re-ingests it.
