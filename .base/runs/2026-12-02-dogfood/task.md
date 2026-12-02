# Task — post-release dogfood (W-0085)

## Request

Use Base v3.0.0 on its own repository the way an adopter would, and record what breaks or confuses
before calling the release good.

## Scope

- Observe: report the real corpus.
- Fleet: scan a directory of Base repositories offline.
- Pack/registry: validate the installed and bundled packs; publish and verify a pack in a throwaway
  index with a generated key.
- Run: execute the DSH adapter in probe mode against this work item under a budget.
- Upgrade: confirm this repository is current.

## Out of scope

Three external repositories: no credentials or remotes are available in this environment. The
program's repository-local outcome constraint is respected and stated in the report.

## Acceptance criteria

- Each surface is exercised with retained evidence.
- Friction is reproduced and dispositioned (fix now, backlog, or expected behavior).
- `docs`/report says plainly what dogfood did not cover.
- Verifier green.
