# Plan

1. `src/run/risk.rs`: policy load (optional), digest, tier evaluation with high precedence.
2. Receipt fields with serde defaults; `run start` flags and the high-risk guard.
3. Status output shows the tier.
4. Tests: unit for precedence/unknown; integration for refuse/override/record.
5. Full gate + commit.

## Material risks

- Treating an empty path set as low would silently permit anything; medium is the safe default.
- Policy globs must use the same matcher as security rules so behavior is consistent.
