# Task — fleet workflow and App contract (W-0069)

## Request

Package the fleet layer for real organizations: a scheduled workflow that scans, checks policy, and
publishes a report, plus the token contract (GitHub App preferred, PAT fallback) and an explicit
statement of what is unverified.

## Scope

- `templates/fleet/fleet.yml` — a reusable workflow: checkout, install Base, scan, policy gate,
  HTML/JSON report, artifact upload.
- `docs/FLEET.md` — App creation and permissions, secret name, cadence, offline alternative, and the
  unverified-live disclaimer.
- A test that parses the template and asserts the required steps and read-only permissions.

## Acceptance criteria

- The template fails the job when policy finds a non-compliant repo.
- No literal token appears anywhere; the token comes from `${{ secrets.* }}`.
- `permissions:` is read-only.
- The test parses the YAML and checks steps, artifact names, and permissions.
- Verifier green.
