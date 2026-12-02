# Plan

1. `src/run/supervisor.rs`: slugging, work-item lookup, spawn + wait, event capture (file or stdout),
   receipt write/read, status, abort.
2. `base run` CLI (start/status/abort) and dispatch without holding the project lock across the child.
3. Tests with the scripted runner: start, receipt fields, duplicate start, status, abort, dry-run,
   missing budget.
4. SPEC/README gain the verb; count table extended.
5. Full gate + commit.

## Material risks

- Blocking start means `abort` cannot kill a concurrent run in this slice; it marks an incomplete
  receipt and that limitation is documented. Kill/stream comes with the supervisor loop.
- The child must never inherit signing keys (already enforced by the protocol builder).
