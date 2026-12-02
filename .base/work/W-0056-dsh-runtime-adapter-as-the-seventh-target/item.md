---
id: W-0056
title: DSH runtime adapter as the seventh target
status: doing
verdict: pending
created: 2026-12-02
tags:
- v3
- phase-0
---

# DSH runtime adapter as the seventh target

## Acceptance Criteria

- [x] Runtime interface: `base canon export` emits `base.canon-export/v1` and C8 tests pass
- [x] DSH target declares class `runtime` and degrades to the shared `AGENTS.md` + `.agents/skills/` fallback
- [x] `base check` reports DSH fidelity per surface and `base sync --check` stays green
- [x] Dogfooded on this repository with evidence retained
- [ ] DSH integration bundle ships under `integrations/dsh/` (plugin consuming `base canon export` at run time)
- [ ] Bundle install/verify instructions in `docs/ADAPTERS.md` with a version-stamped verification

## Evidence

- `base canon export --target dsh` → `class: runtime`, surfaces as recorded in
  `.base/runs/2026-12-02-canon-export/evidence/dsh-target.md`
- `base check` → 28 DSH rows, agent `advisory`, policies `assisted`, no hook file claimed
- `base verify base --run 2026-12-02-canon-export` → Pass (185 tests)
- Grounding: installed DSH `0.2.2-rc.5` docs (`subsystems/skills.md` rank table; `AGENTS.md`
  instruction chain), dated 2026-12-02

## Remaining

The Base-side target is complete and proven. The DSH-side plugin bundle is the last slice: it must
call `base canon export` at run time and is installed by the user (never installed into their profile
by Base). Until it ships, the runtime class degrades to the verified fallback, which is the contract's
required behavior.
