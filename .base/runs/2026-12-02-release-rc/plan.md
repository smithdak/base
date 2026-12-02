# Plan

1. Write `scripts/release_check.py` with S1–S10 and a JSON report.
2. Point the action's `latest` resolution at `v[23].*` and update its description.
3. Write `docs/RELEASE.md` with the matrix, RC status, and the live-proof procedure.
4. Run the check (expect S5 to block), retain the JSON, run the full verifier, commit.

## Material risks

- A check that silently passes without S5 would be worse than no check; the S5 test is explicit and
  requires a run receipt whose runner recorded a live DSH mode.
- Changing the action filter must not stop `latest` from resolving v2 today.
