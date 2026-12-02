# Task — fleet policy packs (W-0068)

## Request

Give an organization one versioned policy it can check every repository against: minimum schema,
required targets, and required packs — with a rollout plan for anything non-compliant.

## Scope

- `.base/fleet/policy.toml` (`base.fleet.policy/v1`): `id`, `version`, `min-schema`,
  `required-targets`, `required-packs`.
- `base fleet policy --check [--json]`: per-repo violations against the latest snapshot, plus the
  policy digest so the check is bound to exact policy bytes.
- `base fleet policy --rollout [--json]`: plan-only, receipted, never mutates a repository.
- `--pack <id>` selects the policy and errors on mismatch.

## Acceptance criteria

- Compliant repo passes; low schema, missing target, missing pack, unmanaged, and error repos each
  produce a named violation.
- The report carries the policy id, version, and SHA-256 digest.
- Rollout names one action per violation and writes a receipt.
- `--pack` mismatch is an error, not a silent fallback.
- Verifier green.
