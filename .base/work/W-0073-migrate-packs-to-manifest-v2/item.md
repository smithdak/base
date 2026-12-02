---
id: W-0073
title: Migrate packs to manifest v2
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Migrate packs to manifest v2

## Acceptance Criteria

- [x] `pack seal` gains a `--to-v2` upgrade that adds schema, requires-base, and empty dependencies before sealing
- [x] The upgrade is idempotent and preserves capabilities and body
- [x] The bundled `software-delivery` pack is v2 and passes `pack check`
- [x] The migration loop for the external base-packs repo is documented
- [x] Tests cover v1 → v2 upgrade and re-sealing

## Evidence

- `src/pack.rs::upgrade_manifest_v2` + `pack seal --to-v2`
- `assets/packs/software-delivery/pack.md` — v2, `requires-base ">=3.0.0, <4.0.0"`, checksum
  `sha256:178eaad3…`, 18 files, `pack check` valid
- `tests/pack_migrate.rs` — v1 upgrade preserves capabilities/body, second run byte-identical;
  bundled pack is v2 and checks
- `docs/CANON.md` — v2 manifest example and the catalogue migration loop
- `base verify base --run 2026-12-02-pack-migrate` → Pass (240 tests)

## Notes

The five external `smithdak/base-packs` packs live in a repository that is not checked out here, so
they are not migrated in this workspace. The portable loop is documented and tested on a fixture; the
external catalogue migration is a mechanical `base pack seal --to-v2` run there.

`W-0074` is unused: the deferred field-score slot was never materialized, so the migration took
`W-0073`. The program plan records the correction.
