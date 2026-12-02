# DSH target evidence — 2026-12-02

## Grounding (installed DSH `0.2.2-rc.5`)

Read from the running installation's documentation, not from memory:

- `docs/subsystems/skills.md` § *Local discovery priority*: the shipped local skill provider scans
  `<projectRoot>/.dsh/skills` (rank 100) and `<projectRoot>/.agents/skills` (rank 200).
- `docs/cookbook/extension-cookbook.md` and the instruction-chain upgrade guides: root `AGENTS.md`
  is read as workspace instructions.

So the fallback pair (`AGENTS.md` + `.agents/skills/`) is a real DSH surface, and DSH has no
harness-native lifecycle hook file in this adapter.

## Export projection

`base canon export --target dsh`:

```json
{
  "class": "runtime",
  "surfaces": {
    "agents": "advisory",
    "mcp": "advisory",
    "path-scoped-rules": "advisory",
    "pipelines": "native",
    "root-instructions": "native",
    "sandbox": "advisory",
    "skills": "native"
  }
}
```

## Check

`base check` reports 28 DSH rows. Representative rows:

```text
agent      builder          dsh  advisory  runtime-adapter  dsh  AGENTS.md (advisory)
policy     session-context  dsh  assisted  dsh-runtime      dsh  AGENTS.md (assisted contract)
```

`base check` exits 0. No target-native hook file is claimed for DSH.

## Dogfood

This repository now declares `dsh` in `.base/base.toml` `targets`; `base sync` regenerated
`AGENTS.md` with the DSH fallback paragraph, and `base sync --check` passes.

## Limitation

The DSH-side integration bundle (the plugin that calls `base canon export` at run time) is not in
this slice. Until it ships, the runtime class degrades to the verified `AGENTS.md` +
`.agents/skills/` fallback, exactly as CONTRACT §1 requires. Tracked as the remaining work of
`W-0056`.
