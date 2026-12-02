---
id: W-0065
title: Fleet incremental scan
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Fleet incremental scan

## Acceptance Criteria

- [x] A local fleet cache stores per-repo posture with a `checked_at` timestamp
- [x] The `--incremental` flag reuses fresh entries and refreshes stale or new ones
- [x] Scan reports cache hits, misses, and whether it wrote the cache
- [x] A 100-repo offline fleet scans with exact counts
- [x] Corrupt cache files are ignored, never fatal

## Evidence

- `src/fleet/cache.rs` — cache schema, TTL freshness, org validation, corrupt tolerance
- `tests/fleet_scan.rs` — posture summary; missing `gh` is explicit
- `tests/fleet_scale.rs` — 100 repos: `80 governed / 15 legacy / 5 unmanaged`, cold misses 100,
  warm hits 100 (cold+warm under 1 s locally)
- `base verify base --run 2026-12-02-fleet-incremental` → Pass (220 tests)

## Notes

TTL is the 60-minute default until `[fleet].cache-ttl-minutes` lands with schema v4 (`W-0082`).
The cache records its org and is ignored on mismatch; error postures are never reused. The cache is
git-ignored.
