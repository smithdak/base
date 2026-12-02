---
work-item: W-0055
run: 2026-12-02-v3-contract
---

# Handoff

**State:** G1 recorded — contract rev 2 is frozen at the digests in
`.base/runs/2026-12-02-v3-contract/approvals/contract-freeze.md`. `W-0055` is in `review`;
`W-0050` is in `review`. Phase 0 implementation may now fan out.

## Frozen artifacts

- `docs/v3/CONTRACT.md` — `sha256:83b7720f…8d1356` (rev 2)
- `docs/v3/SPEC-DELTA.md` — `sha256:d47bb386…52c525`
- `docs/DECISIONS.md` — D-049–D-054, `sha256:786c87fa…dc0201`

Contract changes now require an ADR and Lead sign-off (CONTRACT §11).

## Next actions

1. **W-0056** — DSH runtime adapter: `base canon export --json`, class+fidelity reporting, the
   `AGENTS.md` fallback, plus C7/C8 and the SPEC §7 / `COUNT_WORDS` update. `v3-platform`.
2. **W-0052** — mutation testing + coverage gates (cargo-mutants on config, capability, integrity,
   pack). `v3-verify`.
3. **W-0053** — hook fuzzing + bypass corpus. `v3-verify` with the red team.
4. **W-0054** — adapter conformance fixtures, seven targets. `v3-verify` / `v3-platform`.
5. **W-0051** — close-out, once the owner records the `W-0049` verdict.

Squads must `git merge v3` before branching, and claim items on the board before editing.

## Still open

- `W-0049` needs a human `pass|fail` verdict.

Resume with `base state context`, `base work board`, `git log --oneline -3`.
