# Task — run risk tiers (W-0077)

## Request

Stop a supervised run from touching sensitive paths without an explicit override, and record the
risk classification on the receipt.

## Scope

- `.base/run-tiers.toml` (`base.run.tiers/v1`): `low` and `high` glob lists; high wins.
- `run start --risk-path <path>` (repeatable) and `--allow-high-risk`.
- Receipt gains `risk_tier`, `risk_paths`, `risk_policy_sha256`.
- Unknown scope (no paths supplied) is **medium**, never low.

## Deferred, stated plainly

Auto-approval of low-risk stage gates is **not wired** in this slice. It needs the gate supervisor
that evaluates verifier results during a run; until then, no approval artifact is ever written
automatically. This is recorded in the item and handoff so it cannot be mistaken for done.

## Acceptance criteria

- A high-risk path refuses the start with the matching paths named; `--allow-high-risk` overrides.
- A low-only path set records `low`; the default records `medium`.
- The policy digest is recorded when a policy file exists.
- Tests cover precedence, unknown scope, and the guard.
- Verifier green.
