# Plan

1. `src/fleet/model.rs`: `FleetSnapshot`, `RepoPosture`, `Summary`, serializable.
2. `src/fleet/source.rs`: `FleetSource` trait, `OfflineSource` (directory children), `GhSource`
   (`gh api --paginate`, base64 content), with explicit NotFound vs Unauthorized distinctions.
3. `src/fleet/scan.rs`: build posture from `base.toml` + `base.lock` presence.
4. CLI `base fleet scan`; SPEC/README update; extend the spec tether count table.
5. Fixture test (governed/unmanaged/legacy) through the real binary.
6. Full gate + commit.

## Material risks

- Live GitHub calls cannot be verified locally; the transport is designed so the offline source
  exercises the same scan path, and the live path reports `inconclusive` rather than silence.
- Pagination and base64 decoding are the two places a transport silently drops data; both get unit
  coverage with canned API responses.
