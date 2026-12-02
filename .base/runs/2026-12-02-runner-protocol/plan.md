# Plan

1. Descriptor struct with serde kebab renames and a validator (schema, command, source/event-file
   pairing, heartbeat bounds, known capabilities).
2. Token substitution with an explicit allowlist; unknown tokens error.
3. Environment builder that sets `BASE_RUN_ID`, `BASE_RUN_DIR`, `BASE_WORK_ITEM`, `BASE_SESSION`,
   `BASE_BUDGET_USD` and removes the two signing keys.
4. Event reader validating each NDJSON line via `observe::event::Event`, plus exit-code mapping.
5. Scripted Python runner + integration test that spawns it and validates the stream.
6. Full gate + commit.

## Material risks

- The fake runner must not need a model, network, or a shell-specific feature; plain Python 3.
- Token substitution must not silently leave `{...}` in an argument.
