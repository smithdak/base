---
id: W-0086
title: Installed v1 pack migration path
status: review
verdict: pending
created: 2026-12-02
tags:
- v3.1
- backlog
---

# Installed v1 pack migration path

## Acceptance Criteria

- [x] An adopted `base.pack/v1` pack can move to v2 without breaking the lockfile
- [x] Document the manual path until the command exists

## Evidence

- `base adopt <id> --upgrade --from <dir> --force` replaces the vendored copy at the same version,
  validates capabilities/signature, and rehashes `.base/base.lock` (action `reinstalled`).
- Without `--force`, same-version content changes still fail with the immutability error.
- `tests/pack_migrate.rs::same_version_v1_to_v2_migration_requires_force` — adopts a v1 pack, seals
  the source to v2, proves the refusal, then proves the forced migration and a passing `pack check`
  reporting `schema: base.pack/v2`.
- `docs/CANON.md` documents the migration; changelog records it under v3.0.1 hardening.
- `base verify base --run 2026-12-02-hardening` → Pass.

## Notes

`--force` is intentionally explicit: same-version replacement is the exception, not the upgrade path.
