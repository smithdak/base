---
id: delivery
description: Move a task through intake and record.
stages:
  - use: intake
    gate: plan-approval
  - use: record
---

Run the pipeline and keep one ledger entry for the outcome.
