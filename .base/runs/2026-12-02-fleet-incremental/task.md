# Task — fleet incremental scan (W-0065)

## Request

Make fleet scanning incremental and prove it at scale: a local cache with a TTL, explicit hit/miss
accounting, and a 100-repository offline run.

## Scope

- `.base/fleet/cache.json` under the directory passed to the command.
- `--incremental` reuses entries younger than the TTL (60 minutes while `[fleet]` config is pending
  schema v4) and refreshes stale, new, or errored entries.
- `cache: {hits, misses, written}` in the snapshot.
- A 100-repo offline fixture asserting exact counts.

## Acceptance criteria

- Second incremental scan reports `hits == repos` and `misses == 0`.
- Touching a repo file and scanning with a zero TTL refreshes the entry.
- Removed repos drop out of both snapshot and cache.
- A corrupt cache file is ignored (treated as a cold cache), not fatal.
- 100-repo scan yields `total = 100` with correct status split.
- Verifier green.
