---
id: W-0023
title: Remote Git and path pack adoption plus v0.3.0 release
status: review
verdict: pending
created: 2026-11-28
tags:
- packs
- adopt
- git
- release
---

# Remote Git and path pack adoption plus v0.3.0 release

## Acceptance Criteria

- [ ] base adopt <pack> --from <path|git-url> [--ref <ref>] validates and vendors packs without requiring ~/.base
- [ ] base adopt <pack> --from <git-url> --ref <tag> --upgrade safely upgrades an adopted pack
- [ ] Version bumped to 0.3.0 with updated README, CHANGELOG, SPEC §7, and D-032
- [ ] Cross-platform CI passes and v0.3.0 GitHub Release publishes all platform archives
