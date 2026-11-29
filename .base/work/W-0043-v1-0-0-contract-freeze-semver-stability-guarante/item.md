---
id: W-0043
title: v1.0.0 contract freeze, SemVer stability guarantee, and compatibility tests
status: done
verdict: pass
created: 2026-11-29
tags: []
---

# v1.0.0 contract freeze, SemVer stability guarantee, and compatibility tests

## Acceptance Criteria
- [x] `Cargo.toml` bumped to `version = "1.0.0"` with `CHANGELOG.md` included in package `include`, and `default_base_requirement()` updated to `">=1.0.0, <2.0.0"`.
- [x] `.base/base.toml` upgraded safely via the bridge range (`>=0.9.0, <2.0.0` -> install `1.0.0` -> `>=1.0.0, <2.0.0`).
- [x] Dedicated v1.0.0 contract-freeze tests verify backward-compatible `Config` schema `version = 2` parsing, hook protocol `1`, and `--json` contracts across core CLI verbs.
- [x] `docs/SPEC.md` and `docs/DECISIONS.md` (`D-041`) freeze the `1.x` SemVer stability contract.
