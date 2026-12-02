---
id: W-0072
title: Registry publish and signing
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-2
---

# Registry publish and signing

## Acceptance Criteria

- [x] Publish copies a sealed v2 pack into the index, bumps `index_version`, and signs the exact index bytes
- [x] Verify with the published public key reports a verified signature
- [x] Dry run reports the planned change and writes nothing
- [x] Unsealed or v1 packs are rejected before any write
- [x] Tampering with the signed index fails payload coverage

## Evidence

- `src/registry.rs` — `publish`, DSSE over the serialized index buffer, pack tree copy, version bump
- `tests/registry_publish.rs` — publish → `verified`; tamper → `does not cover`; dry-run no-op with
  `index_version 2` planned; unsealed pack rejected
- `base verify base --run 2026-12-02-registry-publish` → Pass (238 tests)

## Notes

This closes the DSSE verification gap left by `W-0071`: the signature is now exercised end to end with
a generated keypair. The index lock remains the verifier's job; publish never writes it.
