# Task — docs, changelog, migration for v3 (W-0083)

## Request

Make v3.0 self-explanatory and honest: run and registry references, a changelog that distinguishes
proven from unverified, a migration path, and README coverage of the outcomes pillar.

## Scope

- `docs/RUN.md`: runner descriptors, tokens, environment, event stream, start/status/resume/abort,
  budget narrowing, risk tiers, receipts, DSH adapter, limits.
- `docs/REGISTRY.md`: `base.pack/v2`, `base pack seal`, index format, vendor/verify, anti-rollback,
  publish/sign, trust, residual risk.
- `CHANGELOG.md`: `3.0.0` section with Added/Changed/Security/Known gaps.
- `docs/UPGRADING.md`: v3 section, including schema v4 and pack migration.
- `README.md`: outcomes pillar, v3 commands, docs links.

## Acceptance criteria

- Documents match the shipped CLI (flags and behavior named exactly).
- Known gaps (S5 live DSH, live GitHub, residuals from audit #2) are stated, not implied away.
- Verifier green (docs do not break generated-surface checks).

## Honesty constraint

No document may claim the live DSH end-to-end or live GitHub paths are proven.
