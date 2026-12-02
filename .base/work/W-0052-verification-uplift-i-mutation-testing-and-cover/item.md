---
id: W-0052
title: Verification uplift I mutation testing and coverage gates
status: doing
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-0
---

# Verification uplift I mutation testing and coverage gates

## Acceptance Criteria

- [ ] `cargo-mutants` produces a recorded baseline score for `config`, `capability`, `integrity`,
      `pack` — **blocked locally**: the Windows host takes > 12 min per in-place mutant and the
      sandboxed copy exceeded 20 min before its baseline; see
      `.base/runs/2026-12-02-mutation/evidence/environment.md`
- [ ] Mutation gate of at least 80% enforced in scheduled CI (workflow landed; not yet proven by a
      real run)
- [x] `docs/VERIFICATION.md` documents how to run and read every verification layer

## Landed

- `.cargo/mutants.toml` — scoped to the four modules, Windows-tolerant timeouts.
- `.github/workflows/mutation.yml` — weekly + manual, 120-minute cap, artifact upload.
- `scripts/mutation_gate.py` — directory or JSON reports, 0.80 floor, names survivors (proved against
  synthetic 8/10 and 2/10 reports).
- `docs/VERIFICATION.md` — mutation, fuzzing, conformance, benchmarks, and honesty rules.

## Next

Run the bounded command under WSL/Linux and record the real score; then let CI run the full scope.
