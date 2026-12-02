---
work-item: W-0056
run: 2026-12-02-canon-export
---

# Handoff

**State:** G1 frozen. `W-0056` is in progress: the runtime interface (`base canon export`) and
contract test C8 are **done and verified**; adding `Target::Dsh` across config/render/check is the
remaining slice.

## Landed this slice

- `src/export.rs` — `base.canon-export/v1`: config digest, deterministic sorted definitions,
  frontmatter, skill resources, target class/fidelity map.
- `base canon export [--target] [--include-global] [--stamp]` wired through `src/cli.rs` and
  `src/commands/canon.rs`; project-scoped by default.
- `tests/contract_export.rs` — C8, 5 tests, all green.
- `docs/SPEC.md` §7 canon alternation updated; spec tether green.

## Verification

`base verify base --run 2026-12-02-canon-export` → **Pass** (format, clippy, 183 tests,
generated-surfaces). Evidence:
`.base/runs/2026-12-02-canon-export/evidence/verifications/base-20261202T161259.633Z-s1-p56744.json`.

## Next action

1. Add `Target::Dsh`: config target parsing, render fallback (`AGENTS.md` + `.agents/skills/`),
   `base check` fidelity row as a `runtime` class, capability profile, hook generation, and
   conformance fixture. Contract §1 requires class+fidelity per surface.
2. Complete `W-0056` with evidence; then start `W-0052`–`W-0054` on `v3-verify` and Phase 1 Observe.

## Still open

- `W-0049` passed with the remote-CI and live-SCM gaps noted; `W-0051` is now unblocked and needs baseline timings plus three-OS CI proof.
- Registry field score deferred to v3.1 (D-054).

Resume with `base state context`, `base work board`, `git log --oneline -3`.
