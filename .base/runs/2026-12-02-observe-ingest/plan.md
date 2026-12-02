# Plan

1. Define the envelope and typed attributes in `src/observe/event.rs`; validate closed sets and
   compute `id = sha256(JCS(envelope without id) + "\n")` using sorted-key serde_json output.
2. Implement `redact.rs`: normalize repo-relative paths, collapse external paths, drop events whose
   path matches a deny glob, enforce the 8 KiB cap before hashing.
3. Implement `store.rs`: read spool files, parse line by line, reject malformed lines with counts,
   skip existing ids, append to the UTC-date file under the project lock.
4. Add `ObserveCommand::Ingest` to the CLI and dispatch; update `docs/SPEC.md` §7 for twenty verbs.
5. Tests: unit vectors for id determinism and redaction; an integration test that writes a spool and
   runs the real binary twice.
6. Full gate + commit.

## Material risks

- Canonical JSON drift: serde_json maps sort keys by default; document the assumption and test the
  id vector so a future `preserve_order` change fails loudly.
- Path normalization on Windows must not leak drive letters or home directories.
- Spool files are attacker-writable in the supervised model; ingest must treat them as untrusted
  input and never trust a provided `id`.
