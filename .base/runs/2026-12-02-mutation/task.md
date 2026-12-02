# Task — mutation testing and coverage gates (W-0052)

## Request

Make test strength measurable and release-blocking: mutation score ≥ 80% on `config`,
`capability`, `integrity`, and `pack`, enforced in scheduled CI and documented for humans.

## Scope

- `mutants.toml` scoping mutation runs to the four modules and bounding runtime.
- `.github/workflows/mutation.yml` (scheduled + manual) with a score gate.
- `scripts/mutation_gate.py` — parses the mutants report, computes the score, fails below threshold.
- `docs/VERIFICATION.md` — how to run, read, and act on every verification layer.
- A bounded local baseline with real numbers, not an estimate.

## Acceptance criteria

- Baseline mutation score recorded for the four modules; survivors triaged (real gap vs equivalent).
- Gate fails below 80% and names the surviving mutants.
- CI job runs on a schedule and on demand; artifacts retained.
- `docs/VERIFICATION.md` documents mutation, fuzzing, conformance, and benchmarks.
