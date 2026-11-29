---
id: W-0044
title: Multi-channel distribution (Homebrew, Scoop, WinGet, installers, Action @v1)
status: done
verdict: pass
created: 2026-11-29
tags: []
---

# Multi-channel distribution (Homebrew, Scoop, WinGet, installers, Action @v1)

## Acceptance Criteria
- [x] `scripts/install.sh` and `scripts/install.ps1` validate resolved versions safely and support `BASE_VERSION` / `BASE_INSTALL_DIR` consistently.
- [x] `action.yml` is updated for `@v1` GitHub Marketplace readiness and `smithdak/base-packs` CI runs against `smithdak/base@v1`.
- [x] Floating `v1` major tag points to `v1.0.0` while `v0` remains pinned at `v0.9.0`.
- [x] `smithdak/homebrew-tap` ships verified `v1.0.0` `Formula/base.rb`, Scoop `bucket/base.json`, and WinGet 1.6 manifests with real `SHA256SUMS.txt` digests.
