# Plan

1. Fix the adapter taxonomy (`render` / `hook` / `runtime`) and state the rule that blocks a
   hand-written eighth adapter.
2. Specify `base.event/v1`: envelope, event types, redaction invariants, storage layout,
   determinism and ordering.
3. Specify `base.metrics/v1`: descriptor, six metric definitions, `inconclusive` rules.
4. Specify `base.runner/v1`: descriptor, spawn contract, event stream, exit codes, kill/resume,
   budget semantics, fake-runner conformance.
5. Specify `base.registry/v1`: manifest v2, index layout, signing, publish flow, field score.
6. Specify config v4: sections, defaults, validation, unknown-field rejection, migration.
7. Freeze the CLI surface and `--json` keys; state the SemVer promise.
8. Write the compatibility matrix and the security invariants with test obligations.
9. Record SPEC delta and D-049–D-053; validate the tree; commit on `v3`.

## Material risks

- Over-specifying before implementation makes the contract expensive to change; keep every
  interface minimal and versioned, and price changes through an ADR.
- The runtime adapter class is novel; keep DSH's plugin surface behind a descriptor so a failed
  spike degrades to `render` without renegotiating the contract.
- Telemetry schemas attract field creep; enforce a deny-by-default redaction rule and a size cap.
