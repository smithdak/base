# Task — observe report command (W-0059)

## Request

Make the metrics readable: `base observe report` renders the six descriptors, their `inconclusive`
reasons, and diagnostics as text, JSON, or a self-contained HTML page.

## Scope

- `ObserveCommand::Report { format, since, repo }` with `text` default.
- Window resolution: `--since` or the last 30 UTC days; `--repo` reads another checkout read-only.
- Text table, JSON (the `base.metrics.report/v1` document), and dependency-free HTML.
- Integration test: ingest a spool, then report in all three formats.

## Acceptance criteria

- Text output names every metric, its value or `inconclusive (reason)`, and its `n`.
- HTML is self-contained (no external assets), escapes dynamic values, and renders the same numbers.
- JSON is the exact `base.metrics.report/v1` document from `W-0058`.
- SPEC §7 observe alternation becomes `<ingest|report>`; tether green.
- Verifier green.
