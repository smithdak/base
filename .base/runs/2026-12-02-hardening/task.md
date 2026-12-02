# Task — v3.0.1 hardening (W-0087)

## Request

Close the two audit residuals that are cheap, security-relevant, and repository-local: registry
control-plane reparse redirection, and pack `requires-base` being parsed but never enforced.

## Scope

- Registry `vendor`, `verify`, and lock writes refuse symlink/junction components under
  `.base/registry`.
- `base pack check` and `base adopt` reject a pack whose `requires-base` excludes the running binary.
- Regression tests for both.

## Acceptance criteria

- A junction/symlink at `.base/registry` makes `registry index --from`/`--verify` fail with a clear
  error instead of writing outside the checkout.
- `pack check` fails on a sealed pack requiring `>=99`; `adopt` refuses the same pack.
- Existing v1/v2 packs without `requires-base` still pass.
- Verifier green.
