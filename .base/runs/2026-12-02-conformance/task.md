# Task — adapter conformance fixtures (W-0054)

## Request

Lock every harness adapter to a fixed canonical input so a render change that alters any target's
output fails loudly with a target-specific diff instead of drifting silently.

## Scope

- A committed canonical fixture project under `tests/fixtures/conformance/.base/canon/`.
- A golden-output tree under `tests/fixtures/conformance/golden/` covering every rendered path for
  the seven active targets.
- `tests/conformance.rs`: renders the fixture and compares bytes; `UPDATE_CONFORMANCE_GOLDENS=1`
  regenerates intentionally; set equality catches added or removed files.
- A `verified-as-of` stamp in the fixture README.

## Out of scope

- Capturing hook payloads from every real harness (only DSH and Claude are available locally). The
  existing synthetic payload tests remain; real-harness capture stays the remaining criterion.

## Acceptance criteria

- A deliberate adapter change (e.g. a target header) fails the fixture test with a diff.
- Re-running the test without changes is byte-stable.
- Fixtures cover rules (global and path-scoped), agents, skills with resources, pipelines with a
  gate, lifecycle policies, verifiers, and knowledge across all seven targets.
