# Task — fleet model and transport (W-0064)

## Request

Define the fleet posture model and the two ways to obtain it: an offline directory of checkouts
(used by fixtures and air-gapped runs) and the GitHub API (used by real organizations). No required
server; tokens come from the environment only.

## Scope

- `FleetSnapshot` with per-repo posture: schema version, targets, packs, lock presence, status
  (`governed` / `unmanaged` / `legacy`), and an error field.
- `FleetSource` trait with `OfflineSource` and `GhSource` (list + read, pagination, base64).
- `base fleet scan --org <org> [--offline <dir>] [--json]`.
- Summary counts and source label; explicit error when `gh` is absent or unauthenticated.

## Acceptance criteria

- Offline scan over a fixture with governed, unmanaged, and legacy repos yields exact counts.
- A missing `gh` binary or auth failure is an explicit error, never an empty org.
- No token is written to disk or included in output.
- SPEC/README gain the fleet verb; the spec tether's count table is extended.
- Verifier green.
