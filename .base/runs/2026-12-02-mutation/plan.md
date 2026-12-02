# Plan

1. Install `cargo-mutants`, inspect the JSON report shape, and run a bounded baseline on
   `src/capability.rs` to learn the real runtime cost.
2. Add `mutants.toml` scoping the run to `config`, `capability`, `integrity`, `pack` with a
   multiplier that tolerates Windows test time.
3. Add `scripts/mutation_gate.py` and the scheduled workflow; gate at 0.80 with an explicit
   `--min-score` argument.
4. Run the four-module baseline (bounded), triage survivors, record the score.
5. Write `docs/VERIFICATION.md` covering every layer and the exact commands.
6. Full gate, commit.

## Material risks

- Mutation testing is slow: a full four-module run can exceed an hour. The local baseline is
  bounded; the CI job carries the full scope with a timeout.
- Surviving mutants are not automatically bugs (equivalent mutants). Triage each into: real gap
  (add a test), equivalent (exclude with a reason), or timeout (raise the timeout).
- Windows file locking during `cargo mutants` can flake; if so, run with `--jobs 1`.
