# Task — performance and scale (W-0080)

## Request

Prove the v3.0 surfaces hold at production scale: 1,000 repositories, 1,000,000 observe events, and a
sync that does no work when nothing changed.

## Scope

- `scripts/scale_check.py`: generates fixtures, runs the release binary, asserts counts, records
  timings as JSON.
- Fleet: 800 governed, 150 legacy, 50 unmanaged; cold scan and `--incremental` warm scan.
- Observe: 1,000,000 valid `session.tool` events in the spool; `observe ingest`.
- Sync: two runs; second must write nothing and leave bytes/mtimes unchanged.

## Acceptance criteria

- Cold scan reports 1,000 repos with 0 errors; warm scan reports 1,000 cache hits.
- Ingest commits the full event count without dropping or duplicating.
- The second sync reports zero written files and `AGENTS.md` mtime is unchanged.
- The script exits non-zero on any failed assertion and prints a JSON summary.
- Timings are recorded in the run folder.

## Honest limit

These are single-machine offline measurements on a developer laptop, not a hosted benchmark. They
establish that the operations complete and are roughly linear, not a service-level guarantee.
