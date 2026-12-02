# Plan

1. Extend `ObserveCommand` with `Report { format, since, repo }` and a `ReportFormat` value enum.
2. Resolve the window (explicit `--since` or 30 days), load events, scan the evidence index, and
   compute the report.
3. Render text (aligned table), JSON (serde), and HTML (inline CSS, escaped).
4. Update the SPEC/README observe rows for the new subcommand and keep the tether green.
5. Integration test for ingest → report text/json/html; full gate.

## Material risks

- HTML injection through `group.value` (rule ids come from config): escape every dynamic cell.
- Window defaults must be UTC and stable in tests; inject the window rather than reading the clock in
  the renderer.
- `--repo` must not take a write lock on a repository it only reads.
