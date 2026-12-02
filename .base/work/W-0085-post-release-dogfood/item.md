---
id: W-0085
title: Post-release dogfood
status: review
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-4
---

# Post-release dogfood

## Acceptance Criteria

- [x] Observe, fleet, pack/registry, and run surfaces are exercised against this repository at v3.0.0
- [x] Every friction point is reproduced and recorded with a disposition
- [x] A dogfood report cites retained evidence
- [x] Verifier remains green at v3.0.0

## Evidence

- `.base/runs/2026-12-02-dogfood/dogfood.md` — surface table, five friction findings, dispositions,
  and what was not covered
- Evidence files: `observe.json`, `fleet.json`, `pack-installed.json`, `pack-bundled.json`,
  `registry-verify.json`, and a vendored `registry-check/`
- Probe run `.base/runs/2026-12-02-w-0085/` — `completed`, 3 events, $1 cap
- Backlog `W-0086` for the installed v1 pack migration gap; registry workflow documented in
  `docs/REGISTRY.md`
- `base verify base --run 2026-12-02-dogfood` → Pass (262 tests)

## Honest scope

External repositories, published archives, native Linux mutation/fuzz, and live GitHub operations
were not exercised; the report says so explicitly.
