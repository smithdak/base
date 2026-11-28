---
id: W-0027
title: Multi-repo fleet governance audit (base ingest --fleet)
status: done
verdict: pass
created: 2026-11-28
tags:
- fleet
- ingest
- scorecard
- governance
---

# Multi-repo fleet governance audit (base ingest --fleet)

## Acceptance Criteria

- [ ] base ingest --fleet discovers repositories safely without symlink loops or nested fixture double-counting
- [ ] FleetIngestion and standalone Fleet HTML/Markdown/JSON reports include org grade, coverage %, risks, and leaderboard
- [ ] min-score threshold enforces fleet.average_overall after emitting report and JSON
