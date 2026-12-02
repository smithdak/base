# Plan

1. `src/registry.rs`: index types, loader, vendor (copy + git commit), verify (digest,
   compatibility, signature, anti-rollback), lock read/write.
2. `base registry index [--from] [--verify] [--public-key] [--json]`.
3. Fixture test: sealed pack + index; vendor, verify, tamper, rollback.
4. SPEC/README alternation and the verb-count table for twenty-two verbs.
5. Full gate + commit.

## Material risks

- The index digest must cover exact bytes; re-serializing would change them.
- Pack digests must use the same canonical tree checksum as `pack check`.
