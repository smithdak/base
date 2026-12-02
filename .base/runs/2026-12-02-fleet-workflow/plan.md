# Plan

1. Author `templates/fleet/fleet.yml` with pinned actions, read-only permissions, and a Python policy
   gate that fails on `non_compliant > 0`.
2. Write `docs/FLEET.md`: App permissions, secret, schedule, artifacts, offline mode, limits.
3. `tests/fleet_template.rs`: parse the template, assert scan/policy/report steps, permissions, and
   that no token literal is present.
4. Full gate + commit; label the live path unverified in the item and docs.

## Material risks

- A token in a workflow is a supply-chain surface: use the smallest read-only scopes and a dedicated
  App installation token, never a broad PAT by default.
- The template runs `base` from a release download; pin a version and verify via the installer.
