# Task — pack manifest v2 (W-0070)

## Request

Make packs self-describing and self-verifying: `base.pack/v2` adds schema, compatibility, declared
dependencies, provenance, and a checksum over the canonical tree.

## Scope

- Manifest fields: `schema`, `requires-base`, `dependencies`, `provenance`, `checksum`.
- Canonical tree checksum: sorted repo-relative paths and file digests, excluding the manifest's own
  `checksum:` line and the detached signature file.
- `base pack seal <path>` writes the checksum; `base pack new` scaffolds a sealed v2 pack.
- `base pack check` verifies the checksum when present and reports schema/dependencies.

## Acceptance criteria

- A sealed pack passes; one byte changed fails with the expected/actual checksums.
- Unknown manifest fields, invalid dependency ids, and unparseable semver requirements are rejected.
- Legacy v1 manifests (no `schema`) still check as before.
- `pack new` produces a v2 manifest with a valid checksum.
- Verifier green.
