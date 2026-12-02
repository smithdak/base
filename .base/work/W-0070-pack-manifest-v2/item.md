---
id: W-0070
title: Pack manifest v2
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Pack manifest v2

## Acceptance Criteria

- [x] The manifest accepts schema, requires-base, dependencies, provenance, and checksum with validation
- [x] Tree checksum is canonical, excludes its own line, and is verified by `pack check`
- [x] `pack seal` writes the checksum and `pack new` scaffolds a sealed v2 manifest
- [x] Tampering and invalid dependency or version requirements are rejected
- [x] Verifier green

## Evidence

- `src/pack.rs` — `base.pack/v2` fields, semver/dependency/provenance validation, canonical
  `tree_checksum` (sorted paths + digests, checksum line stripped), `seal_manifest`
- `src/commands/pack.rs` — `pack seal`, checksum verification in `check`, v2 scaffold sealed on `new`
- `tests/pack_v2.rs` — sealed check, tamper mismatch, invalid dependency, legacy v1 still valid
- `base verify base --run 2026-12-02-pack-manifest` → Pass (232 tests)

## Finding: drafting must re-seal

`canon new --pack` on a sealed v2 pack invalidated the checksum and broke `pack check`. Fixed by
re-sealing after Base-made edits; a hand edit still requires explicit `base pack seal`. The existing
draft workflow test caught this, which is why it exists.

## Notes

Legacy v1 manifests (no `schema`) remain valid and unchecksummed. The five official packs migrate in
`W-0074`.
