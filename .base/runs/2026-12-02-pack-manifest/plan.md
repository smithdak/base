# Plan

1. Extend `PackManifest` with optional v2 fields and validation (schema literal, semver requirement,
   dependency ids/requirements, provenance shape, checksum format).
2. Add `tree_checksum(root)` that hashes sorted path+digest pairs, omitting the checksum line from
   `pack.md` and excluding `pack.dsse.json`.
3. Add `seal_manifest(root)` (rewrite frontmatter) and a `pack seal` subcommand; make `pack new`
   scaffold v2 and seal it.
4. `pack check` verifies the checksum and reports schema/dependencies.
5. Tests: seal/check round trip, tamper, invalid dependency, legacy v1.
6. Full gate + commit.

## Material risks

- Self-referential checksum: strip the checksum line before hashing, then write it back.
- Frontmatter rewriting must preserve the body and line endings.
