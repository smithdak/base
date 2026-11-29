---
id: W-0047
title: Authenticated verifier evidence, audit integrity, and atomic/day-one reliability
status: done
verdict: pass
created: 2026-11-29
tags: []
---

# Authenticated verifier evidence, audit integrity, and atomic/day-one reliability

## Acceptance Criteria
- [x] `base verify` supports `--sign [--key-file]`, embeds monotonic `sequence`, `git_head`, and `suite_sha256`, writes atomically via temp+`persist_noclobber`, and strips `BASE_SIGNING_KEY` from child subprocesses.
- [x] `latest_passing_verifier_evidence`, `base approve`, and `base log --verify` reject future-dated `finished_at` timestamps, verify evidence HMACs, enforce signed receipts under `--require-signed`, and use handle-safe key loading + golden HMAC vector tests.
- [x] `base start` auto-detects the repo default branch and `base start --force` preserves valid `.base/base.toml`; `base sync` writes atomically and tolerates expected pre-existing files; `start --migrate` handles symlinked root files.
- [x] Packs reject `.git`/`git~1` paths, `adopt --upgrade` preserves recorded `ref` pins and restricts Git protocols, `canon::split_frontmatter` accepts EOF `---`, `.base/.gitattributes` (`* -text`) preserves CRLF invariance, and `Config::load` hints upgrades on unknown fields.
