# Plan

1. Make `FleetSnapshot`/`Summary` deserializable (owned `schema` string) so snapshots round-trip.
2. `fleet scan` saves a snapshot after a successful scan.
3. `FleetCommand::Report { format, out }`: load the newest two snapshots, compute delta, render.
4. HTML renderer with inline CSS and escaping; JSON as `{current, previous, delta}`.
5. Integration test through the real binary: scan, mutate the fleet, scan, report.
6. Full gate + commit.

## Material risks

- Snapshot filename ordering must sort by time: use `%Y%m%dT%H%M%S%.3fZ`.
- A corrupt snapshot should be skipped with a warning, not fail the report, unless none remain.
