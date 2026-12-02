# Plan

1. Author a minimal but complete canon fixture (every kind, one path-scoped rule, one gated
   pipeline, context and guard policies, a skill resource).
2. Add `tests/conformance.rs`: load the fixture with `Config::default()` plus all seven targets,
   render, and compare against goldens; support an explicit regeneration env var.
3. Generate the goldens once, inspect the seven targets' outputs, then re-run without regeneration
   to prove byte stability.
4. Add a fixture README with the verified-as-of date and regeneration instructions.
5. Run the full gate and commit.

## Material risks

- Snapshot tests can bless a bug: mitigate with targeted assertions on semantic content (DSH
  fallback line, Cursor hook shape, path-scoped rule placement) so the goldens are not the only
  oracle.
- Golden churn on intentional adapter changes is expected; the regeneration flag makes it deliberate.
