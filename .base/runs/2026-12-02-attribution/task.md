# Task — observe attribution (W-0060)

## Request

Show which rules actually earn their context budget: how often each rule blocked an action, what it
costs in always-on tokens, and the resulting tokens-per-deny. Skills report their token cost and an
honest `not-instrumented` usage status, because `base.event/v1` records no skill activation.

## Scope

- `src/observe/attribution.rs`: windowed rule/skill attribution from composed canon + events.
- `base observe attribution [--rule <id>] [--json]`.
- Text and JSON rendering; SPEC/README alternation update.

## Acceptance criteria

- A rule row carries id, scope (`always-on`/`path-scoped`), token estimate, denial count,
  denies-per-100 tool events, and tokens-per-deny (`null` when no denials).
- `--rule` filters to one rule; an unknown rule is an explicit error, not an empty table.
- Skills carry token estimate, resource count, and `usage: "not-instrumented"`.
- Unit tests cover the ROI math, zero-denial behavior, and filtering.
- Verifier green.
