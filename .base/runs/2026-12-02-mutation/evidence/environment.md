# Mutation baseline — environment finding (2026-12-02)

## What was built and proved

- `cargo-mutants 27.1.0` installed.
- Scope measured: **542 mutants** across `config` (225), `integrity` (229), `pack` (63),
  `capability` (25).
- `scripts/mutation_gate.py` proved against synthetic reports: 8 caught / 10 viable passes at 0.80;
  2 caught / 10 viable fails and lists survivors.
- `.github/workflows/mutation.yml` runs the full scope weekly and enforces the gate.

## What could not be proved locally

Mutation execution on this Windows host is impractical:

| Attempt | Result |
|---|---|
| Sandbox copy, `--file` ignored (542 mutants), `--jobs 8` | Baseline build exceeded 20 min; killed |
| Sandbox copy, scoped to `capability.rs` (25 mutants), `--jobs 4` | Baseline build stalled; orphaned cargo locks blocked the next run |
| `--in-place`, scoped to `capability.rs`, lib tests, serial | Baseline ok in 0 s, then **one mutant in > 12 min** |

The in-place attempt left `src/capability.rs` mutated when killed; it was restored with
`git checkout` and the suite re-verified (77 unit tests pass, clean tree).

## Consequence

The baseline **score is not recorded** and the gate is **not yet proven in CI**. This is a real
`inconclusive`, not a pass. Two paths close it:

1. Run the same command in WSL/Linux, where cargo-mutants is supported and builds are fast.
2. Let the scheduled workflow run once and attach its artifact.

Until one of those produces a report, `W-0052` stays open and no release may claim the mutation gate.

## Commands

```console
# bounded, Linux/WSL
cargo mutants --re '^src/capability\.rs' --cargo-test-arg --lib --jobs 4 --timeout 60
# full scope (CI)
cargo mutants --timeout 120 --output mutants.out
python3 scripts/mutation_gate.py mutants.out --min-score 0.80
```

## WSL attempt (round 6)

WSL (`agents`, Ubuntu 24.04) already had Rust 1.93 at `~/.cargo/bin`. `cargo-mutants 27.1.0` was
installed there (the Linux release build itself took ~35 minutes on this host).

A scoped run of `capability.rs` (25 mutants) was copied to `~/base-mut` and started with
`--jobs 8`. The sandboxed baseline build — the same fresh-target compile that stalled on Windows —
**exceeded 25 minutes without reaching a single mutant** and was stopped. No score was produced.

## Conclusion

Mutation execution is not viable on this host in either environment. The gate must run on a native
Linux CI runner (the scheduled workflow), where the build is cached and the runner is not
I/O-bound. This is an **infrastructure proof gap**, not a code or design gap: the config, the
workflow, and the score gate are in place and the gate logic is proved against synthetic reports.

Do not claim the mutation gate until a real CI artifact exists.
