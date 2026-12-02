# Plan

1. Define `RuleAttribution`, `SkillAttribution`, and `AttributionReport` in `src/observe/attribution.rs`.
2. Join composed canon (rule bodies, `paths:` scope, skill bodies/resources) with windowed
   `session.tool` events keyed by `rule_id`.
3. Compute tokens via `capability::estimate_tokens`, denies-per-100, and tokens-per-deny.
4. Wire `base observe attribution [--rule]` with text and JSON; update SPEC/README.
5. Unit tests on a small in-memory canon plus an integration smoke test on this repository.
6. Full gate + commit.

## Material risks

- Skill usage has no event type in `base.event/v1`; claiming usage would be fabrication. Report
  `not-instrumented` and file the observation for a future event schema.
- Rules that never fire must not be silently dropped: they are the pruning candidates, which is the
  point of the report.
