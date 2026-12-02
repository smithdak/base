---
id: guard-shell
description: Guard shell execution.
event: pre-tool-use
mode: guard
command:
  - echo
  - guard
match-tools:
  - Bash
timeout-seconds: 10
fail-closed: true
---

Deny destructive shell commands before they run.
