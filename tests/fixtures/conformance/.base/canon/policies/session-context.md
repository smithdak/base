---
id: session-context
description: Inject current state at session start.
event: session-start
mode: context
command:
  - base
  - state
  - context
timeout-seconds: 10
---

Load the current work item and handoff before acting.
