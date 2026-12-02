---
id: W-0069
title: Fleet workflow and App contract
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Fleet workflow and App contract

## Acceptance Criteria

- [x] A reusable workflow template runs fleet scan, policy check, and report with artifact upload
- [x] The template requests read-only permissions and takes the token from a secret, never a literal
- [x] `FLEET.md` documents App-preferred auth, scopes, cadence, and the unverified-live status
- [x] A test parses the template and asserts the required steps and permissions
- [x] Verifier green

## Evidence

- `templates/fleet/fleet.yml` — weekly + manual, pinned actions, `contents: read`, policy gate that
  fails on `non_compliant > 0`, artifacts for scan/policy/report
- `docs/FLEET.md` — App permissions (Metadata/Contents read), `BASE_FLEET_TOKEN`, cadence, offline
  mode, and the explicit unverified-live note
- `tests/fleet_template.rs` — parses the YAML, asserts steps, permissions, secret usage, and that no
  token literal exists
- `base verify base --run 2026-12-02-fleet-workflow` → Pass (228 tests)

## Honest limit

The live GitHub path and the workflow itself have not run against a real organization: no token was
available. This is structural verification — the same commands are proven offline, but the transport
and the App installation flow remain unverified.
