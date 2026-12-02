# Plan

1. `registry.rs`: `publish(pack, index, key, dry_run)` — validate sealed v2, compute digest, upsert
   entry, bump version, serialize, sign exact bytes, copy pack, write files.
2. DSSE signing reuses `attest::dsse_pae` and the key-id helper so the payload type matches the
   verifier exactly.
3. CLI `registry publish` with `--index`, `--key-file`, `--dry-run`.
4. Tests: publish → verify; tamper → coverage failure; dry-run no-op; unsealed/v1 rejected.
5. Full gate + commit.

## Material risks

- Signing re-serialized JSON instead of the exact bytes would produce a signature that never
  verifies; serialize once and sign that buffer.
- The index lock is updated by verify, not publish; a publish followed by verify is the adoption path.
