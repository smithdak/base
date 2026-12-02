# Task — canon export and the DSH runtime adapter (W-0056)

## Request

Ship the runtime-interface half of the v3 contract: `base canon export --format json` as a
deterministic, project-scoped projection of composed canon, plus the DSH target as the first
`runtime` adapter with an `AGENTS.md` fallback.

## Scope this slice

- `base canon export [--format json] [--target <target>] [--include-global] [--stamp]`
- `base.canon-export/v1` payload: `config_digest`, sorted `definitions`, `targets` with class and
  per-surface fidelity.
- Contract test C8 (`tests/contract_export.rs`).
- `docs/SPEC.md` §7 canon row gains `export` so the spec tether stays green.

## Out of scope this slice

- Adding `Target::Dsh` to the config/render/check surface (next slice; the contract's fallback path
  keeps the six existing targets valid meanwhile).

## Acceptance criteria

- Export is byte-identical across runs without `--stamp`; `--stamp` adds only `generated_at`.
- `config_digest` is `sha256:` over the JCS payload of intent+lock digests.
- Global-only definitions are excluded unless `--include-global`.
- C8 passes; `cargo fmt`, `clippy -D warnings`, `cargo test`, `base sync --check` remain green.
