---
id: W-0046
title: Fail-closed hooks, root discovery, self-protection, and bypass hardening
status: done
verdict: pass
created: 2026-11-29
tags: []
---

# Fail-closed hooks, root discovery, self-protection, and bypass hardening

## Acceptance Criteria
- [x] `strip_extended_prefix` is byte-safe (no UTF-8 panic on multibyte paths) and `pre_tool` catches panics/errors to emit target-native deny (with Claude `"onFailure": "block"`).
- [x] `find_project_root` prefers `.base/base.toml` across all ancestors over nested `.git`; `hook.rs` also respects `CLAUDE_PROJECT_DIR`, `BASE_PROJECT_ROOT`, and tool working-dir fields.
- [x] Implicit policy self-protection guards `.base/base.toml`, `.base/packs/**`, `.base/native/**`, `.base/runs/**/approvals/**`, and generated hook surfaces against agent writes/deletes.
- [x] Pending gate verifies `- request-sha256` & signature (when configured), treats `denied` as blocking, scopes to mutating/shell tools, and blocks global-flag/`work move --verdict`/`git -c alias.*`/`$(...)`/Windows ADS/8.3/interpreter/`read_and_purge` bypasses.
- [x] `state.rs` reads `current-work` and `handoff.md` via `read_safe_relative_file` without echoing raw pointer contents.
