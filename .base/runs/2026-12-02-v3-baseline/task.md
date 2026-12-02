# Task — v3 baseline and v2.0 close-out (W-0051)

## Request

Close `W-0049` (done — pass), cut the `v3` integration baseline, and record the timings every later
phase will be compared against.

## Scope

- Record the repository state, toolchain, and measured gate timings at the v3 baseline.
- Record the residual proof gap: the three-OS CI matrix cannot run from this machine.
- Move `W-0051` to review; no product code changes.

## Acceptance criteria

- `W-0049` is `done` with a human verdict and retained evidence.
- `v3` branch exists at the baseline commit; the working tree is clean apart from this record.
- Baseline timings are captured from a real verifier run, not estimates.
