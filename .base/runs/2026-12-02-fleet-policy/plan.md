# Plan

1. `src/fleet/policy.rs`: policy struct + loader, digest, per-repo check, rollout plan, receipt.
2. `base fleet policy [--check|--rollout] [--pack <id>] [--json]`.
3. Tests: compliant vs low-schema / missing-target / missing-pack / unmanaged / error; digest present;
   rollout actions; pack mismatch error.
4. SPEC/README alternation update.
5. Full gate + commit.

## Material risks

- Policy drift is a governance claim: the digest must cover the exact bytes read.
- Rollout must stay plan-only; no repository bytes change in this slice.
