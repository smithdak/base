# Task — schema v4 migration (W-0081)

## Request

Land the v4 config shape and an explicit, atomic, non-enabling migration path.

## Scope

- Config v4 tables: `[observe]` (+`pricing`), `[fleet]`, `[run]` (+`runners`, `risk-tiers`),
  `[budget]`, `[registry]`, all `deny_unknown_fields`.
- `base upgrade --to 4`: version 4, `requires-base = ">=3.0.0, <4.0.0"` (machine-owned exception),
  `[observe] enabled = false` for upgraded repositories, never enables fleet or run. Idempotent.
- Refuse unknown targets and downgrades.

## Explicitly deferred

Consuming `[run].default-runner` and `[budget]` defaults in `base run` waits for the 3.0.0 version
bump (`W-0084`): v4's `requires-base = ">=3.0.0, <4.0.0"` is by design incompatible with this 2.0.0
development binary, and rewriting it to match would violate the frozen contract. The tables are
parsed, validated, and round-tripped now; they become load-bearing at release.

## Acceptance criteria

- v4 config with all tables parses; unknown keys are rejected.
- Upgrade writes version 4, the contract requirement, and `observe.enabled = false`; a second run
  reports `already_upgraded`.
- Fleet and run are not enabled by the upgrade.
- `--to 5` and a downgrade both fail.
- Verifier green.
