# Plan

1. Add `CanonCommand::Export` to the CLI and a shared-lock dispatch arm.
2. Implement `src/export.rs`: payload structs, `config_digest`, deterministic definition ordering,
   frontmatter projection, skill resources, and the target class/fidelity map.
3. Wire `canon export` in `src/commands/canon.rs`; support `--target` filtering and `--stamp`.
4. Update `docs/SPEC.md` §7's canon alternation to `<new|list|export>`; the spec tether then passes.
5. Add `tests/contract_export.rs` (C8): determinism, schema, digest shape, sorted definitions,
   existing body paths, target map, `--stamp` behavior.
6. Run the full gate and commit.

## Material risks

- `serde_json` map ordering: the default `Map` is `BTreeMap`, so object keys serialize sorted; note
  this assumption in the code so a future `preserve_order` feature does not silently break JCS.
- Global definitions live outside the repo: their `body_path` must be prefixed `<global>/` and must
  never be emitted by default.
- Fidelity must not overclaim: the target map lists only surfaces with target-level fidelity;
  per-definition enforcement remains `base check`'s job.
