# Conformance fixture evidence — 2026-12-02

## Coverage

`tests/fixtures/conformance/golden/` contains **30 rendered files** across all seven targets:
root instructions (`CLAUDE.md`, `AGENTS.md`, Copilot instructions), native path-scoped rules
(Claude/Cursor/Copilot), agents (five surfaces), skills with resources, pipeline skills and VS Code
prompt, lifecycle hook/settings files for six targets, and Cursor rules.

## Byte stability

```text
test every_rendered_path_matches_its_golden ... ok
test fixture_outputs_carry_expected_semantics ... ok
```

Re-running without `UPDATE_CONFORMANCE_GOLDENS=1` produces identical bytes on every path.

## Drift detection (proved, not assumed)

Appending one line to `golden/CLAUDE.md` and re-running:

```text
`CLAUDE.md` drifted from its conformance fixture.
first difference at line 1: ...
```

Restoring the golden returns the suite to green. The diff is target-specific because it names the
drifted path and the first differing line.

## Semantic assertions (independent of the goldens)

The suite also asserts the fixture renders every required surface, that the shared `AGENTS.md`
carries the DSH fallback paragraph and the declared gates, and that a natively path-scoped rule is
omitted from always-on `CLAUDE.md` (it must live in `.claude/rules/scoped-rule.md`).

## Remaining gap

Hook payload fixtures captured from **real** harnesses: only DSH and Claude are available locally,
and DSH has no hook surface in this adapter. The existing synthetic payload tests remain; real
capture for Codex/Copilot/Cursor/Gemini/Antigravity requires those runtimes and is the residual
criterion on `W-0054`.
