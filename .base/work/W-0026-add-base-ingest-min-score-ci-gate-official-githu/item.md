---
id: W-0026
title: Add base ingest --min-score CI gate, official GitHub Action, and verified install scripts (v0.3.2)
status: done
verdict: pass
created: 2026-11-28
tags:
- ci
- github-action
- ingest
- distribution
- release
---

# Add base ingest --min-score CI gate, official GitHub Action, and verified install scripts (v0.3.2)

## Acceptance Criteria

- [ ] base ingest --min-score <0..100> fails non-zero when scorecard overall is below threshold while still emitting report and JSON
- [ ] Root action.yml composite GitHub Action runs drift checks, scorecard summary, min-score gate, and optional sticky PR comment, dogfooded in ci.yml
- [ ] SHA256-verified scripts/install.sh and scripts/install.ps1 and README docs shipped in v0.3.2 with floating v0 tag
