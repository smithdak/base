# Task — registry publish and signing (W-0072)

## Request

Make the registry writable: publish a sealed pack into an index, bump the index version, and sign the
exact index bytes so offline verification proves authorship.

## Scope

- `base registry publish --pack <path> [--index <dir>] [--key-file <path>] [--dry-run]`.
- Require a sealed `base.pack/v2` manifest; the manifest checksum must match the tree.
- Copy the pack to `<index>/packs/<id>/<version>`, upsert the index entry, bump `index_version`, write
  `index.json` and `index.json.dsse` (DSSE over the exact file bytes).
- Dry-run prints the plan and touches nothing.

## Acceptance criteria

- Publish then `registry index --verify --public-key <pub>` reports `verified`.
- Tampering with the signed index fails payload coverage.
- Dry-run leaves `index.json`, `index.json.dsse`, and `packs/` unchanged.
- An unsealed or legacy v1 pack is rejected before any write.
- Verifier green.
