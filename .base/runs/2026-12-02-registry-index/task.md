# Task — registry index and offline verification (W-0071)

## Request

A git-backed registry index that can be vendored once and verified offline: every pack digest, every
`requires-base` requirement, and an anti-rollback lock.

## Scope

- `base.registry/v1` index JSON: `index_version`, `updated_at`, packs with versions, path, digest,
  `requires_base`.
- `base registry index --from <path>` vendors `index.json`, an optional `index.json.dsse`, and the
  `packs/` tree, recording the source commit when it is a git checkout.
- `base registry index --verify` runs fully offline: schema, digests, compatibility, signature when
  keys are supplied, and lock checks.
- `.base/registry/index.lock` records version, digest, previous digest, commit, and signature key.

## Acceptance criteria

- A valid index verifies offline; a tampered pack fails naming the pack.
- A lower `index_version` fails; the same version with different bytes fails; the same version and
  bytes is idempotent.
- An unsatisfied `requires-base` fails.
- A DSSE signature is verified when present and trusted keys are supplied; unsigned is reported as
  unsigned, never as verified.
- Verifier green.
