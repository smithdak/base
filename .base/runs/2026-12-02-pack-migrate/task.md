# Task — migrate packs to manifest v2 (W-0074)

## Request

Move official packs onto `base.pack/v2` without hand-editing YAML: a portable upgrade path, plus the
bundled pack migrated and sealed.

## Scope

- `base pack seal <path> --to-v2`: add `schema: base.pack/v2`, a `requires-base` floor, and an empty
  `dependencies` list when absent, preserve capabilities and body, then seal. Idempotent.
- Migrate `assets/packs/software-delivery` and prove it with `pack check`.
- Document the loop for the external `smithdak/base-packs` catalogue.

## Acceptance criteria

- A v1 manifest upgrades to v2, checks, and re-running the upgrade changes no bytes except a
  refreshed checksum.
- The bundled pack is v2 and passes `pack check`.
- The external migration command is documented.
- Tests cover the upgrade and idempotence.
- Verifier green.
