# Task — fleet remediation (W-0067)

## Request

Turn fleet findings into action, plan-first: a remediation plan per repository, and a capped,
receipted apply that can upgrade legacy checkouts in place.

## Scope

- `base fleet remediate [--plan|--apply] [--max-prs <n>] [--offline <dir>]`.
- Plan derives from the latest snapshot: `legacy` → upgrade, `unmanaged` → adopt, `error` → investigate.
- `--apply` requires an offline directory (a local checkout whose repo can be upgraded); GitHub PR
  campaigns are out of scope for this slice and say so.
- Every run writes a receipt under `.base/fleet/remediation/`.

## Acceptance criteria

- Plan mode mutates nothing and lists the exact command per finding.
- Apply upgrades legacy checkouts with the same binary, capped by `--max-prs`, and records exit
  status per repo.
- Apply without `--offline` fails with an explicit message.
- A fixture proves a v2 checkout becomes v3 with a lockfile after apply.
- Verifier green.
