# Task — v3 contract, schema v4, and interface schemas (W-0055)

## Request

Freeze the v3.0 interface contract so six squads can build in parallel without renegotiating
boundaries: event schema, metrics schema, runner protocol, registry manifest, config v4, adapter
classes, CLI surface, compatibility matrix, and security invariants.

## Scope

- `docs/v3/CONTRACT.md` — the frozen contract (target behavior, not shipped behavior).
- `docs/v3/SPEC-DELTA.md` — how v3.0 amends `docs/SPEC.md` §2–§7.
- `docs/DECISIONS.md` — D-049 through D-053.
- Config section registry design; the physical split of `src/config.rs` lands with the first new
  section (`W-0061`), so the contract is not blocked on a refactor.

## Out of scope

- Implementing the schemas in Rust (W-0057 onward).
- Contract conformance tests (next slice of W-0055; required before G1 sign-off).

## Acceptance criteria

- Contract document covers every interface named in the program plan §5.3.
- SPEC delta is traceable to the existing SPEC sections.
- Five decisions recorded with context, decision, and commitments.
- `base check` and `base sync --check` remain green (docs-only change).
