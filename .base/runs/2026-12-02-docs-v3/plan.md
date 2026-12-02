# Plan

1. Write `docs/RUN.md` and `docs/REGISTRY.md` against the actual CLI and code.
2. Add the `3.0.0` changelog entry and the v3 migration section.
3. Update README (pillar, commands, docs table, status note).
4. Run the full verifier; commit.

## Material risks

- Docs drift is the failure mode; every flag is checked against `base <verb> --help` or the CLI enum.
- Overstating S5 or live GitHub would undo the audit's honesty.
