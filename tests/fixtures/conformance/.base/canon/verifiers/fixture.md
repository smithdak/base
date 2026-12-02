---
id: fixture
description: Prove the fixture renders and the suite is wired.
checks:
  - id: echo
    run:
      - echo
      - ok
    timeout-seconds: 30
---

A smoke check; a real project would point this at its own suite.
