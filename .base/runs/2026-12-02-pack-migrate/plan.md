# Plan

1. `pack::upgrade_manifest_v2(root)` — line-based frontmatter upgrade that never touches the body.
2. `pack seal --to-v2`; keep plain `seal` unchanged.
3. Migrate the bundled pack with the new flag and verify it.
4. Tests: v1 → v2 upgrade + check; idempotent second run.
5. Docs: the `for` loop for base-packs; full gate.

## Material risks

- Line-based rewriting can duplicate keys; guard on existing `schema:`, `requires-base:`,
  `dependencies:` lines.
- The bundled pack changes bytes, so the repository's lockfile for the *installed* copy is unaffected
  (installed packs are vendored copies); re-adoption is a separate action.
