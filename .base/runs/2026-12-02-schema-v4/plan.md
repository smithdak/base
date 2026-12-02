# Plan

1. Extend `Config` and its intent view with the v4 tables; accept version 4 in validation and
   serialization, and keep the lockfile path for v3+.
2. `upgrade --to <3|4>` with target validation, v4 requirement rewrite, and the observe opt-out.
3. Unit test for parsing/round-tripping and strict keys; integration test for upgrade, idempotence,
   and refusal paths.
4. Full gate + commit.

## Material risks

- `Config` loses `Eq` because prices and caps are floats; nothing relies on `Eq`.
- Serialization must include the new tables or upgrade would silently drop them — the intent view was
  extended deliberately.
