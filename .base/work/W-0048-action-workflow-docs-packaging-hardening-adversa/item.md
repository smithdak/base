---
id: W-0048
title: Action/workflow/docs/packaging hardening, adversarial tests, and v1.0.1 ship
status: done
verdict: pass
created: 2026-11-29
tags: []
---

# Action/workflow/docs/packaging hardening, adversarial tests, and v1.0.1 ship

## Acceptance Criteria
- [x] `action.yml`, `.github/workflows/release.yml`, and `.github/workflows/pages.yml` harden `@v1` major tag resolution, `--require-signed` enforcement, tag-vs-`Cargo.toml` CI gating, SHA-pinned third-party actions, scoped permissions, and build provenance attestation.
- [x] `README.md`, `docs/SPEC.md`, `docs/ADAPTERS.md`, `docs/CANON.md`, `docs/UPGRADING.md`, `docs/DECISIONS.md` (`D-042`), `CHANGELOG.md`, and `website/index.html` align claims cleanly with enforced reality and drop the unclaimed `cargo binstall base-cli` line.
- [x] Adversarial regression test suite proves every reproduced bypass/failure stays fixed on Linux, macOS, and Windows CI, and fresh adversarial review returns `CRITICAL=0 HIGH=0 MEDIUM=0 LOW=0 — VERDICT: PASS`.
- [x] `v1.0.1` released live with updated `v1` tag, `smithdak/homebrew-tap` manifests, and passing `smithdak/base-packs` CI.
