# Plan

1. Make `RepoPosture` deserializable and add `CacheStats` to `FleetSnapshot`.
2. `src/fleet/cache.rs`: load/save `.base/fleet/cache.json`, RFC 3339 freshness, corrupt-tolerant.
3. `scan_cached(source, org, cache_path, ttl_minutes, incremental)` reusing fresh entries and
   counting hits/misses.
4. Add `--incremental` to `fleet scan`; default TTL 60 minutes until `[fleet]` config lands.
5. Tests: cache round-trip, refresh with TTL 0, removed repo, corrupt cache, 100-repo scale.
6. Full gate + commit.

## Material risks

- Cache reuse across different orgs would mix postures: the cache records its org and is invalidated
  on mismatch.
- Error entries must not be reused: a transient failure should retry on the next scan.
