# Decision Log — base

Founding decisions, recorded 2026-07-14. ADR-style: context, decision, what it commits us
to. Newest entries at the bottom.

---

## D-001: Built for one user first

- **Status:** accepted (2026-07-14)
- **Context:** A system designed for a hypothetical team front-loads governance,
  onboarding, and ecosystem work before anyone uses it daily.
- **Decision:** v1's user is Dakota. Team features (shared parts, connectors, onboarding
  kits, cross-team governance) are explicitly out of scope until the personal system is
  daily-useful.
- **Commits us to:** optimizing for one person's real workflow over hypothetical adopters.

## D-002: Neutral core, dev pipelines first

- **Status:** accepted (2026-07-14)
- **Context:** The system could be a dev tool (assume repos, builds, diffs) or a general
  work OS (pipelines over any work). A dev-only core makes generalizing later a rework; a
  general-first build delays daily usefulness.
- **Decision:** The core's concepts — work, pipelines, runs, gates, knowledge — are
  domain-neutral and never assume code. The first shipped pipeline family is software
  delivery, because that is the daily use.
- **Commits us to:** keeping dev-specific vocabulary out of core types; new pipeline
  families (research, writing, automation) must require zero core changes.

## D-003: Multi-harness via canonical definitions + adapters

- **Status:** accepted (2026-07-14)
- **Context:** The system must work across Claude Code, Codex, and Copilot — not be
  configuration for any single vendor's harness.
- **Decision:** All agents, pipelines, rules, and knowledge are authored once in a
  vendor-neutral **canon**. Per-harness **adapters** compile the canon to each harness's
  native surfaces (`.claude/` + `CLAUDE.md`; `AGENTS.md` + Codex prompts; Copilot
  instructions + prompt files). You work *inside* whichever harness you opened; they all
  see the same brain. An orchestrator-of-harnesses (headless routing/dispatch) is a
  possible later layer, not v1.
- **Commits us to:** never hand-editing compiled output; adapter fidelity being explicit
  (see SPEC — enforcement matrix); the canon format being the real product.

## D-004: Plain files in git are the substrate

- **Status:** accepted (2026-07-14)
- **Context:** State could live in files, SQLite, or a hosted service.
- **Decision:** All state — work items, run artifacts, history, knowledge, config — is
  plain files (Markdown/JSON/TOML) in git. No database, no server, no auth. Files are
  diffable, agent-legible from every harness, and cost zero infrastructure.
- **Commits us to:** every feature being expressible as file reads/writes; anything that
  needs a query engine waits until files demonstrably fail.

## D-005: Rust for the CLI and tooling

- **Status:** accepted (2026-07-14)
- **Decision:** The `base` CLI is Rust — single static binary, cross-platform, fast, no
  runtime dependency on Node/Python.
- **Commits us to:** hand-rolling some agent-ecosystem plumbing that TypeScript gets free;
  accepting slower iteration in exchange for a durable, dependency-free tool.

## D-006: Harness-resident interaction; the CLI is plumbing

- **Status:** accepted (2026-07-14)
- **Decision:** Day-to-day work happens inside Claude Code / Codex / Copilot via compiled
  commands and context. The CLI compiles (`sync`), validates (`check`), and manages state
  (`work`, `log`) — touched occasionally, like `git config`. The CLI never runs the agent
  loop.
- **Commits us to:** the harness being the engine; CLI scope staying lifecycle-only.

## D-007: Global install + per-project overlay

- **Status:** accepted (2026-07-14)
- **Decision:** One home-directory install (`~/.base/`) holds the global canon; each
  project carries a thin `.base/` overlay for its specifics plus its own state. `base sync`
  compiles global + overlay into the project's harness surfaces.
- **Commits us to:** a defined merge order (overlay wins), and drift protection via a
  manifest of generated-file hashes.

## D-008: v1 core concepts — gates, runs + history, knowledge loop

- **Status:** accepted (2026-07-14)
- **Decision:** Four concepts make up the v1 core:
  - **Human approval gates** — declared checkpoints where the system must stop for the
    human, enforced by each harness's strongest native mechanism.
  - **Artifact runs + history** — every pipeline run gets a durable artifact folder plus an
    append-only `history.jsonl` ledger.
  - **Knowledge/learnings loop** — deliberate capture and promotion of lessons into canon.
  - **Pipelines declared as data, compiled to prose** — stage sequences are declarations;
    stage bodies are authored prose; the compiler composes, never interprets.
- **⚠ Deferred, not rejected:** **evidence-gated verification** ("done requires captured
  proof, not an agent's say-so") is not in v1 core. The `runs/` artifact shape reserves an
  `evidence/` subfolder so it can be added later without a breaking change (SPEC §5, §10).
- **Commits us to:** these four being the whole core until real use demands more.

## D-009: All three adapters ship in v1

- **Status:** accepted (2026-07-14)
- **Decision:** v1 ships Claude Code, Codex, and Copilot adapters. Claude Code is the
  reference (richest surface); Codex and Copilot prove the canon isn't secretly shaped
  around any one harness.
- **Commits us to:** designing the canon against three targets from day one, with honest
  per-target fidelity rather than least-common-denominator features.

## D-010: Lean spec, then walking skeleton

- **Status:** accepted (2026-07-14)
- **Decision:** First deliverable is a short architecture spec (`docs/SPEC.md`), then
  immediately a walking skeleton: one pipeline defined once in canon, compiled to at least
  two harnesses, run end-to-end. The spec stays honest because code follows within days.
- **Commits us to:** not speccing beyond what the skeleton will exercise.

## D-011: Compile pipelines to current repo-scoped skill surfaces

- **Status:** accepted (2026-07-14)
- **Context:** The original spec named Claude commands and Codex custom prompts. Claude Code has
  unified custom commands with skills, while Codex custom prompts are deprecated and user-scoped;
  Codex now discovers repository skills under `.agents/skills/`.
- **Decision:** Compile pipelines to `.claude/skills/<id>/SKILL.md` for Claude Code and
  `.agents/skills/<id>/SKILL.md` for Codex. Keep Copilot prompt files under `.github/prompts/`.
- **Commits us to:** tracking harness discovery changes explicitly and preferring durable,
  repository-scoped native surfaces over preserving outdated path names.

## D-012: Walking-skeleton schema and honest gate fidelity

- **Status:** accepted (2026-07-14)
- **Context:** The skeleton needed an exact frontmatter schema and a per-cell answer for which gates
  are mechanically enforced.
- **Decision:** Canonical IDs are lowercase kebab-case; pipelines contain an ordered `stages` list;
  each stage reference has `use` and optional `gate`; every pipeline ends in `record`. Stage approval
  is assisted on Claude and Codex and advisory on Copilot. The default-branch standing denial is
  enforced on Claude, assisted on Codex, and advisory on Copilot.
- **Commits us to:** failing validation on missing stage/gate references, never overstating a prose
  checkpoint as enforcement, and keeping the matrix generated from the same config as adapters.

## D-013: Kanban work items use explicit human verdicts

- **Status:** accepted (2026-07-15)
- **Decision:** Work items live in folders and move through the fixed statuses `todo`, `doing`,
  `review`, and `done`. Every item has acceptance criteria plus an explicit verdict; moving to
  `done` requires a human-selected `pass` or `fail`. Checked criteria are evidence, not the source
  of that verdict.
- **Commits us to:** stable work-item folder paths, a CLI-only four-column board, and preserving the
  distinction between checklist completion and the human outcome call.

## D-014: Repo-stamped outputs compile from repo-resident canon

- **Status:** accepted (2026-07-15)
- **Context:** The fix pipeline could have been authored in the freshly initialized global canon.
  Generated files are hash-stamped into the project manifest, so a surface sourced only from
  `~/.base` makes `sync --check` fail on every environment lacking that global canon (verified:
  a fresh clone with `BASE_HOME` pointed at a nonexistent directory).
- **Decision:** Definitions that shape a repo's generated surfaces live in that repo's
  `.base/canon/`. The global canon seeds new projects and holds personal defaults; it is never the
  sole source of a committed surface. Promotion global→project means copying into the repo.
- **Commits us to:** environment-independent drift checks (CI-safe, clone-safe), and accepting
  duplication between layers as the price of reproducibility.

## D-015: MCP servers are harness config, admitted by rule

- **Status:** accepted (2026-07-15)
- **Context:** MCP registration has no canon kind; each harness has a native surface (`.mcp.json`,
  `~/.codex/config.toml`, `.vscode/mcp.json`). Every active server costs context tokens each turn
  and widens the prompt-injection surface.
- **Decision:** MCP stays outside canon until cross-harness duplication demands an adapter cell.
  Admission rule: a server earns a slot only for capability a CLI cannot replicate more cheaply —
  discoverable capability such as schema introspection, semantic search, OAuth-gated APIs without a
  good CLI, or live interactive surfaces. Registrations default to read-only / least privilege;
  write access is granted deliberately per server, and the active set is re-audited periodically.
  Applied: the GitHub remote MCP server is registered in `.mcp.json` with full access granted
  explicitly (2026-07-15), accepted knowing write-capable MCP tools bypass the Bash-bound push
  gate; closing that side door is tracked as W-0002.
- **Commits us to:** weighing every proposed server against its CLI alternative, and treating an
  idle server as a cost, not a neutral.

## D-016: Descriptive docs are generated, tethered, or deleted

- **Status:** accepted (2026-07-15)
- **Context:** The canon → `sync` pipeline already makes generated surfaces drift-proof
  (`sync --check`), and DECISIONS.md is append-only so it cannot go stale. That leaves
  hand-written prose describing current code behavior as the one artifact class that rots
  silently — nothing breaks when it diverges. SPEC §7's CLI table was the first instance.
- **Decision:** Every doc claim about current behavior gets one of three treatments:
  **generate** it from the source of truth, **tether** it with a mechanical check that fails
  the build on drift, or **delete** it and let the intent doc stay silent. Intent docs
  (SPEC, DECISIONS) stay upstream of code: diverging from them is a decision, recorded here
  first. Applied: `tests/spec.rs` tethers SPEC §7 — verb set, `work` subcommand set,
  documented flags, the global `--json` promise, and the verb-count prose — to the clap
  definition; drift in either direction fails `cargo test`.
- **Commits us to:** never adding a hand-maintained behavior mirror without an attached
  check, and treating a failing tether as "update the doc or the code deliberately," never
  as a test to silence.

## D-017: Global knowledge is a library, adopted by copy

- **Status:** accepted (2026-07-15)
- **Context:** Rendering global-canon knowledge into instruction files put pointers in committed
  output whose sources live outside the repo; one promoted lesson made `sync --check` fail on
  every machine lacking that global canon (W-0004, reproduced). SPEC §5's "global knowledge
  reaches every project on next sync" and D-014 could not both hold via render-time merging.
- **Decision:** Committed surfaces render **repo-resident knowledge only**. The global canon is a
  personal library: it seeds new projects, and an existing project adopts a lesson by copying it
  into its own `.base/canon/knowledge/`. `base check` warns about global-only entries awaiting
  adoption — excluded honestly, never silently. Vendoring on sync (manifest-owned copies written
  by `base sync`) is the recorded upgrade path if multi-project use makes copy-adoption tedious.
- **Open residual (W-0005):** global-only rules, agents, and pipelines still render into
  committed output — the same hazard with a larger payload; they need the same treatment.
- **Commits us to:** nothing outside the repo is ever the sole source of committed bytes, and
  every exclusion the renderer makes is visible in `base check`.

## D-018: The whole global layer is seed-and-adopt

- **Status:** accepted (2026-07-15)
- **Context:** W-0005 reproduced D-017's hazard for the remaining canon kinds, with a larger
  payload: one global-only rule/agent/stage/pipeline made a single `sync` write seven files —
  full rule bodies into all three instruction files plus four brand-new generated files — all
  irreproducible without that global canon. Stages compound it: they inline into pipeline skills,
  so per-kind render filters alone would still let a project pipeline smuggle global stage bytes
  into committed output.
- **Decision:** D-017's rule covers every canon kind. Committed surfaces compile from
  repo-resident definitions only; the global layer seeds new projects and serves as a library
  adopted by copy. `base check` warns per excluded global-only definition (kind, id, adoption
  path). A project pipeline referencing a global-only stage is a **validation error**, not a
  warning, because the composition would commit foreign bytes. This narrows D-007's "sync compiles
  global + overlay" to seed-and-adopt semantics — said here explicitly rather than left ambiguous.
- **Commits us to:** render output being a pure function of the repo alone; the global canon
  never silently changing any committed surface; adoption always being a visible copy in the
  project's history.

## D-019: skillsmith stays separate; skills arrive as harness-level plugins

- **Status:** accepted (2026-07-15)
- **Context:** Dakota also maintains skillsmith (github.com/smithdak/skillsmith), a Claude Code
  skills monorepo — 14 skills in 4 installable plugins, with its own validate→generate→check
  pipeline, trigger-hit-rate evals, and security rules. The question was whether to fold that
  functionality into base and seed the system with those skills. Absorbing it would reverse
  SPEC §9 (plugin/marketplace runtime is a non-goal), split the toolchain (Rust vs. Bun/TS,
  against D-005), and pull a Claude Code-only artifact format into a vendor-neutral canon
  (against D-003/D-009).
- **Decision:** The repos stay separate with a defined division of labor. **base** is the
  per-project operating system: pipelines, gates, rules, work, runs, knowledge. **skillsmith**
  is the personal skill library and its distribution channel. Skillsmith capability reaches
  projects via user-level plugin install (`/plugin marketplace add smithdak/skillsmith`) —
  treated the way D-015 treats MCP servers: harness config outside canon, never committed
  bytes. Routing rule for new additions: a project's way of working → base canon; a portable
  personal technique → skillsmith. Know-how worth keeping is distilled into canon knowledge
  per D-017 (authored rewrite, not a copy of plugin bytes); a skill that becomes part of a
  standard gated delivery flow gets promoted the same way, as a base pipeline.
- **Commits us to:** base never growing plugin/marketplace machinery; skill installs staying
  user-scoped and out of committed surfaces; promotion into canon always being an authored
  rewrite so no committed byte's sole source is the skillsmith repo.

## D-020: Project-type packs live in the global library, adopted by copy

- **Status:** accepted (2026-07-15)
- **Context:** W-0007 recovered a planning-era idea: curated canon bundles for project types we
  build repeatedly, Sitecore first. The open questions were where pack sources live and how
  adoption works. Research run `2026-07-15-research-sitecore-pack-contents` weighed the options
  against D-001/D-002 (one user, lean core) and D-017/D-018 (seed-and-adopt, repo-pure surfaces).
- **Decision:** A pack is a folder in the global library — `~/.base/canon/packs/<pack-id>/` —
  mirroring the canon kind subfolders (`rules/`, `knowledge/`, `pipelines/`, `agents/`) plus a
  `pack.md` manifest carrying inventory, adoption instructions, and provenance. `packs/` sits
  outside the kind folders the compiler reads, so pack contents are invisible to `sync` until a
  project adopts them by copying files into its own `.base/canon/` — the same visible-copy
  semantics as D-018, grouped by project type instead of kind. Zero core changes. Pack content
  follows the D-019 boundary: project-resident ways of working only; portable personal technique
  stays in user-level skills. Applied: the Sitecore pack (one rules file, three knowledge files,
  deliberately no pipelines or agents) is the first instance, drafted via writing run
  `2026-07-15-write-sitecore-pack-draft`.
- **Commits us to:** packs never being a compiler concept until real multi-project use demands
  one; adoption always being a visible copy in the adopting repo's history. A `base adopt
  <pack>` helper is the recorded upgrade path when copy-adoption proves tedious.

## D-021: Stage-gate approval is an artifact, not an utterance

- **Status:** accepted (2026-07-15)
- **Context:** Stage approval was `assisted` on every target — compiled STOP prose the agent is
  trusted to obey — and the W-0006/W-0007 session showed the failure mode: a session directive
  stood in for plan approval with no record beyond prose the agent wrote about its own judgment
  call (W-0008). Consent was the one state the system still kept only in conversation.
- **Decision:** A stage-approval gate may declare `satisfied-by`, a run-folder-relative artifact
  path (declarations stay data — a path, a flag; no conditions, per D-008). Protocol: the agent
  writes `<satisfied-by>.request` describing what needs approval and stops; the human records
  the verdict from outside the session via `base approve <run> <gate> [--deny]`, which writes an
  create-new stamped record (who, when, verdict, note). All three adapters compile hooks that
  deny covered mutating tools while any configured request lacks its response, deny ordinary
  agent writes to configured response paths, and reject direct agent invocation of `base approve`.
  Either verdict lifts the pending mechanical block; generated
  pipeline contracts route `denied` to `record aborted`. Standing directives satisfy a gate only
  as recorded approvals citing their source (`--note`). Because post-denial routing is behavioral,
  artifact approval is reported as `hybrid-hook` on all three targets, subject to their runtime and
  trust prerequisites.
- **Accepted trade-offs:** any pending request blocks the whole session's mutating tools, not
  just the gated run (one user, v1 — recorded, not solved); the gate scan fails open on IO
  errors so a filesystem oddity cannot brick a session (the push denial keeps fail-closed); in
  the unlikely config with artifact gates but no default-branch denial gate, the push check
  still rides along in the shared hook binary — over-enforcement accepted over new machinery. The
  record is not authenticated or filesystem-immutable: a same-account process can bypass hooks or
  forge bytes, and `by` is self-asserted. External authority/signing is required for that threat
  model.
- **Commits us to:** gate satisfaction never living only in conversation; approval records
  being create-new through the supported CLI (a changed decision is a new run, not an edited file);
  the enforcement matrix reporting the guardrail honestly per target.

## D-022: Base is the operating-model core; packs are repo-vendored composition layers

- **Status:** accepted (2026-07-20)
- **Context:** The rezidnt `.claude/` harness proved a richer operating discipline than Base's
  walking skeleton: specialist roles, session handoff, lifecycle hooks, maker/checker separation,
  and typed verification. Rebuilding those capabilities in a second harness would duplicate Base's
  canon compiler, adapters, state, and drift controls. D-020's flat copy into `.base/canon/` also
  loses pack identity, order, provenance, and any safe upgrade path.
- **Decision:** Base is the single vendor-neutral operating-model core. Adopted packs are copied
  intact into `.base/packs/<id>/`, recorded in ordered `[[packs]]` config entries with semantic
  version and per-file SHA-256 hashes, and loaded between the global library and `.base/canon/`.
  Later packs override earlier packs by canonical ID; the project overlay wins last. Every byte
  affecting generated output remains in the repository. `base adopt <pack> --upgrade` replaces an
  adopted pack only when its installed files still match their recorded hashes and the library
  supplies a strictly newer version; a changed same-version pack is rejected as mutable.
- **Amends:** D-001's one-user scope and D-020's copy-flattened, zero-core pack model. Team reuse is
  now in scope through files and git; hosted collaboration, registries, and services remain out.
- **Commits us to:** deterministic composition order, visible provenance, immutable pack versions,
  local-edit protection, and project overrides that are separate from managed pack bytes.
- **Failure posture:** Config replacement is atomic and pack upgrade retains a backup, but replacing
  a multi-file pack plus its config record is not a crash-atomic database transaction. A crash-time
  mismatch is detected as pack drift and may require manual recovery from the retained backup.

## D-023: Skills, agents, policies, and verifiers are first-class canon

- **Status:** accepted (2026-07-20)
- **Context:** As verified against official product documentation on 2026-07-20, Claude Code,
  Codex, and Copilot all discover repository Agent Skills; all three have project-scoped custom
  agent surfaces; all three have repository lifecycle hooks for equivalent events. Base's July 14 mapping
  treated Codex/Copilot agents as advisory and Copilot skills as prompt files, which is already
  stale. Rezidnt's useful structure cannot be expressed honestly as only rules and pipelines.
- **Decision:** Add canonical `skills/`, `policies/`, and `verifiers/` alongside native agent
  rendering. Skills are complete directories (a required `SKILL.md` plus optional resources), not
  flattened prose. Policies declare lifecycle event, portable full-name tool globs, mode, command
  argv, timeout, and
  failure posture; Base normalizes hook protocol differences. Verifiers declare direct argv checks
  with timeouts and typed `pass | fail | inconclusive` results. Feature fidelity is reported per
  definition and target. Codex `session-end` compiles to explicit assisted prose because its
  documented `Stop` event is turn-scoped rather than equivalent.
- **Amends:** D-008's verification deferral and D-019's statement that skills can only arrive as
  user-scoped harness plugins. Skillsmith remains a separate authoring/distribution product; Base
  now owns repository operating-model skills that must be reproducible with the project.
- **Commits us to:** open Agent Skills as the shared skill substrate, isolated adapter mappings,
  verified-as-of notes for volatile surfaces, and collision checks wherever canon kinds share a
  target path.

## D-024: Cross-session continuity and verification evidence use typed file contracts

- **Status:** accepted (2026-07-20)
- **Context:** Rezidnt's tracked current slice and handoff file make a fresh session productive,
  while its verifier gauntlet refuses to coerce missing proof into success. Base reserved run
  evidence but did not own a verifier or a standard continuity surface.
- **Decision:** Project continuity lives under `.base/state/`: `current-work` points at an existing
  work item and optional `handoff.md` carries matching `work-item` plus an existing `run` slug in
  frontmatter, the state of play, and a non-empty next action. Switching work rejects a stale
  handoff; clearing state removes both files. `base state` validates and exposes this context to
  humans and lifecycle hooks. `base
  verify <suite>` executes canonical direct-argv
  checks; missing executables and timeouts are `inconclusive`, non-zero exits are `fail`, and only
  all-zero completion is `pass`. `--run` records a timestamped JSON report under that run's
  `evidence/verifications/` directory.
- **Commits us to:** never inferring success from absent execution, retaining exact argv plus stream
  byte counts and hashes for every recorded check, retaining raw output only after explicit
  per-check opt-in, and keeping continuity portable across harnesses.

## D-025: Adapter fidelity is profile-specific and hook-native, not a security claim

- **Status:** accepted (2026-07-20)
- **Context:** A falsification pass against current official product documentation found that Codex
  now discovers trusted repository hooks at `.codex/hooks.json`; Copilot's Agent Skills and
  `.github/prompts` files belong to different execution profiles; and raw matcher regex has
  different anchoring semantics across targets. The earlier binary `enforced | assisted | advisory`
  matrix also overstated what a repository hook can guarantee.
- **Decision:** Emit native lifecycle hooks for Claude Code, Codex, and Copilot wherever lifecycle
  events are equivalent. Codex project hooks require trust of the exact generated definition;
  `session-end` remains assisted rather than being incorrectly mapped to turn `Stop`. Emit every
  Codex/Copilot pipeline once as a neutral Agent Skill and additionally emit Copilot VS Code prompt
  files as a separate profile. Replace pass-through regex with `match-tools` full-name globs compiled
  to anchored regular expressions. `base check` reports `native`, `native-hook`, `partial-hook`,
  `hybrid-hook`, `assisted`, or `advisory` together with profile, scope, and prerequisites. Codex
  pre/post-tool policy coverage is `native-hook` only for the documented portable matcher subset;
  broader or empty matchers are `partial-hook`. Built-in and canonical
  fail-closed Codex/Copilot guards deny when Base hook protocol 1 is absent; fail-open policies skip.
- **Adapter correction:** A live Copilot CLI 1.0.72 probe on 2026-07-20 showed that its built-in
  GitHub MCP server exposes `github-mcp-server-*` tool names rather than Claude/Codex-style
  `mcp__github__*` names. Base maps that known namespace explicitly and reports other Copilot MCP
  matchers as `partial-hook` until their server-name mapping is known.
- **Security boundary:** Hook guards are deterministic workflow controls, not authorization. The
  default-branch guard covers common git/git.exe refspecs and GitHub MCP writes, but aliases,
  wrappers, disabled/untrusted hooks, host timeouts, and concurrent local mutation remain outside
  its guarantee. Server-side branch protection is authoritative. Stage approval is `hybrid-hook`:
  pending mutation is blocked, while denial-to-abort routing remains behavioral.
- **Commits us to:** re-verifying volatile product surfaces before adapter changes, never conflating
  Copilot VS Code/CLI/cloud modalities, surfacing bootstrap and trust prerequisites, and describing
  repository enforcement no more strongly than its mechanism supports.

## D-026: Team-safe local state and native coexistence are explicit inputs

- **Status:** accepted (2026-07-20)
- **Context:** A reusable core must work in established repositories and on concurrent branches.
  Whole-file target ownership otherwise forces teams to discard unrelated native configuration,
  while max-plus-one work IDs can collide without a Git conflict.
- **Decision:** Existing target-specific instruction/configuration may be moved into an allowlisted
  `.base/native/` mirror and composed into manifest-owned output. Markdown appends; JSON recursively
  merges with Base winning scalar/type conflicts. New work IDs atomically reserve
  `.base/work/.ids/W-NNNN`, and the CLI exposes the reservation path as part of the item. Teams
  commit the entire work change; the common reservation filename forces duplicate cross-branch IDs
  into Git conflict. `base check` rejects duplicate metadata IDs and mismatched reservations.
  Handoffs bind both `work-item` and `run`, so pickup never guesses the active attempt.
  Base CLI operations also coordinate through `.base/.lock`: shared for reads/verifiers and
  exclusive for config, pack, generated output, work, approval, and state mutation. Adoption holds
  a shared global-library lock while its project mutation lock is active.
- **Rejected alternative:** keep a separate Rezidnt-style template repository and let every project
  reconcile native files manually. That duplicates canon, adapters, state, and drift semantics—the
  exact split Base is intended to eliminate.
- **Commits us to:** project-specific portable behavior living in canon, target-specific migration
  input remaining visible in git, and team-collision detection being mechanical rather than a naming
  convention.

## D-027: Generated text identity is line-ending canonical

- **Status:** accepted (2026-07-20)
- **Context:** Git can materialize the same tracked text as LF or CRLF according to repository and
  client settings. Raw-byte manifest checks therefore report false drift in an otherwise equivalent
  Windows checkout, and Base cannot safely replace an established repository's root
  `.gitattributes`.
- **Decision:** Hash rendered and existing valid UTF-8 generated content after CRLF-to-LF
  normalization. Keep invalid/non-UTF-8 resources byte-exact. Sync still writes the renderer's
  bytes; normalization defines generated identity only and does not mutate project Git policy.
- **Rejected alternative:** scaffold or append root `.gitattributes` rules for every generated path.
  That creates ownership and merge conflicts in established repositories and still depends on Git
  configuration being applied before verification.
- **Commits us to:** testing CRLF equivalence and semantic drift separately, and never normalizing
  verifier evidence streams or immutable pack inputs under this rule.

## D-028: Ingesting another system is deterministic modeling plus an authored pack, never a transcode

- **Status:** accepted (2026-07-21)
- **Context:** Clients arrive with an existing agent system (agents, skills, slash commands, hooks,
  workflows) and want it migrated into Base as a reusable pack that both reproduces the old behavior
  and improves it by adding Base's operating model. Base already compiles canon → harness surfaces;
  the missing capability is the inverse plus a way to author the resulting pack. A naive byte
  transcoder would violate D-019/D-023 (promotion into canon is an authored rewrite, not a copy of
  vendor bytes) and D-003 (canon is vendor-neutral). Verified against code.claude.com/docs on
  2026-07-21: Claude Code plugins (`.claude-plugin/plugin.json`) now bundle a system into one
  distributable — near 1:1 with a Base pack — while subagents (~16 frontmatter fields) and hooks
  (~30 events, 5 types) have outgrown what vendor-neutral canon can represent.
- **Decision:** Split ingestion along Base's existing seam (D-006). A deterministic Rust reader
  (`base ingest <path>`) models a Claude Code source — plugin manifest first, else loose `.claude/` —
  into a portable inventory plus a canon mapping/fidelity report (`native | partial | manual |
  out-of-canon`), surfacing every artifact, every Claude-only knob, and every unrecognized file so
  nothing is silently dropped. `base ingest` never writes canon. Pack authoring is a separate,
  agent-driven, gated step; `base pack new` scaffolds a library skeleton and `base pack check`
  validates a drafted pack's manifest, paths, and canonical frontmatter before adoption. MCP
  registrations stay out of canon (D-015). Claude Code source formats are volatile: the reader
  records a verified-as-of date and re-verifies before the mapping changes (D-025).
- **Rejected alternative:** a mechanical transcoder foreign→canon. It smuggles vendor shape into
  vendor-neutral canon, reproduces the source's flaws instead of improving on them, and makes the
  foreign bytes the sole source of committed canon — exactly what D-018/D-019 forbid.
- **Commits us to:** ingestion that reports rather than writes canon; honest per-artifact fidelity
  over a false sense of completeness; and pack promotion always being an authored rewrite, proven by
  `base pack check` and adoption before it is trusted.

## D-029: Ingest understands for a redesign; migration is capability-first, not a mirror

- **Status:** accepted (2026-07-21)
- **Context:** Running D-028's reader against a real 145 MB Sitecore system (`D:\MISE\old`, ~11k
  files) exposed that the "map each source thing to a canon slot" framing produces a *mirror of the
  mess*. 324 of 379 "artifacts" were `settings.local.json` permission entries; 38 bespoke directories
  were opaque "unmapped"; and the source itself was over-built — 24 agents including an 8-member
  `security-*` scanner family and an 8-member `*-expert` family where a few roles + gated pipelines +
  domain knowledge would be better. A faithful 1:1 port preserves fragmentation the client would be
  better off without.
- **Decision:** Migration understands the source in order to design a *better* base-native system,
  not to mirror it. The Rust reader's job is understanding only: it summarizes harness config
  (permissions/MCP) instead of enumerating it (D-015), classifies the whole tree by content type
  (knowledge / state / tooling / generated) into per-directory rollups, and surfaces capability
  clusters and redundancy signals (name-affix and identical-tool families, over-large agent counts)
  so fragmentation is visible. It accepts either the project root or the `.claude` directory itself.
  The *design* is the `/migrate` agent's, under a written architecture doctrine
  (`knowledge/migration-architecture.md`): capability-first, a minimal role set (analyst / implementer
  / reviewer + only genuinely distinct specialists), capabilities as gated pipelines with verifiers,
  domain expertise as knowledge, base-native naming — with a human gate on the proposed architecture
  before any authoring. State, generated output, and bespoke tooling are classified and flagged
  rebuild/drop, never copied.
- **Rejected alternative:** a routing map that assigns every source file a destination and a
  fidelity, i.e. a faithful port. It reproduces over-fragmentation and treats the source's structure
  as authoritative when the whole reason to migrate is that it is not.
- **Amends:** D-028's fidelity-mirror emphasis. The reader still reports honestly and never writes
  canon; but the target is a redesign, and "understand" means expose structure and redundancy, not
  propose a slot for every file.
- **Commits us to:** the reader exposing signals rather than deciding; migration defaulting to
  consolidation and base-native naming; and every merge, rename, and drop being a recorded,
  human-approved architecture decision.

## D-030: Add Cursor native adapter with honest shell-hook fidelity

- **Status:** accepted (2026-11-28)
- **Context:** Engineering teams frequently split across Claude Code, Codex, GitHub Copilot, and
  Cursor. Leaving Cursor uncompiled forces teams to maintain `.cursor/rules/`, `.cursor/agents/`,
  `.cursor/skills/`, and `.cursor/hooks.json` separately, recreating the configuration drift Base
  exists to eliminate. Re-verifying official documentation on 2026-11-28 confirmed Cursor natively
  supports project rules (`.cursor/rules/*.mdc` with `alwaysApply: true`), subagents
  (`.cursor/agents/<id>.md`), Agent Skills (`.cursor/skills/<id>/SKILL.md`), and project hooks
  (`.cursor/hooks.json`, `version: 1`).
- **Decision:** Add `Target::Cursor` (`cursor`) as a first-class default target alongside `claude`,
  `codex`, and `copilot`. Render `.cursor/rules/base.mdc`, `.cursor/agents/<id>.md`,
  `.cursor/skills/<id>/SKILL.md` (skills and pipelines), and `.cursor/hooks.json`, and compose
  allowlisted `.base/native/.cursor/rules/base.mdc` and `.base/native/.cursor/hooks.json` overlays.
  Map `session-start` → `sessionStart`, `pre-tool-use` → `beforeShellExecution`, `post-tool-use` →
  `afterShellExecution`, and `session-end` → `sessionEnd` using Cursor's native JSON protocol
  (`permission: "deny"`, `user_message`, `agent_message`, `additional_context`, `failClosed: true`).
  In keeping with D-009/D-025, report `pre-tool-use` / `post-tool-use` policies as `native-hook`
  only when `match-tools` is limited to `Bash`, and `partial-hook` when broader or empty.
- **Commits us to:** maintaining Cursor alongside the existing three targets in `base check`,
  `base sync`, `base __hook`, `docs/ADAPTERS.md`, and cross-platform CI tests without overstating
  shell-hook coverage as full-tool coverage.

## D-031: Zero-setup multi-harness ingestion and executive governance scorecard

- **Status:** accepted (2026-11-28)
- **Context:** `base ingest` previously required an initialized `.base/` project root even when the
  user was not recording `--run` evidence, and only inspected Claude Code `.claude/` / plugin trees.
  Teams adopting Base arrive with mixed setups across Claude Code, Cursor, Codex, and GitHub
  Copilot, and need a zero-friction way to audit AI sprawl, vendor lock-in, and missing governance
  controls before initializing Base.
- **Decision:** Allow `base ingest <path>` to run anywhere without an initialized project when
  `--run` is omitted, expand deterministic discovery to Cursor (`.cursor/`), Codex
  (`AGENTS.md`, `.codex/`), GitHub Copilot (`.github/`), and shared `.agents/skills/`, and compute a
  deterministic `Scorecard` (`overall`, `grade`, `sprawl`, `portability`, `governance`, `findings`).
  Add `--report <PATH>` to emit either Markdown or a self-contained HTML executive scorecard.
- **Commits us to:** keeping `base ingest` read-only with deterministic scoring grounded strictly in
  observed files and clusters, never guessing unverified runtime behavior.

## D-032: Direct pack adoption from local paths and Git repositories

- **Status:** accepted (2026-11-28)
- **Context:** Vendored packs previously required first copying or scaffolding into
  `~/.base/canon/packs/<id>/` before `base adopt <pack>` could install them. Teams sharing
  internal or commercial domain packs across repositories need a reproducible way to adopt and
  upgrade directly from a local folder or a Git repository (and pinned tag/branch/commit) without
  requiring a hosted package registry (preserving SPEC §9).
- **Decision:** Add `--from <PATH|GIT_URL>` and `--ref <REF>` to `base adopt <pack>`. When
  `--from` is supplied, Base resolves the pack from a local directory or shallow-cloned Git
  repository (supporting both multi-pack repos under `packs/<id>` or `canon/packs/<id>` and
  single-pack repo roots containing `pack.md` + canon folders), validates canonical frontmatter via
  `Canon::load_pack_dir` and pack integrity via `pack::build_record`, and installs or upgrades
  `.base/packs/<id>/` using the same immutable SHA-256 contract.
- **Commits us to:** keeping pack distribution git/filesystem-native with zero registry server
  dependencies, while preserving hash-pinned immutability and local-edit protection.

## D-033: CI governance gate via `base ingest --min-score` and first-party Composite GitHub Action

- **Status:** accepted (2026-11-28)
- **Context:** Engineering teams adopt Base across many repositories using GitHub Actions. Once a
  team runs `base ingest` locally, they need an automated CI guardrail to block regressions in
  multi-harness sync, AI sprawl, or governance controls on pull requests without deploying or
  maintaining a hosted backend service, plus simple verified installation scripts (`install.sh` /
  `install.ps1`) that check release SHA-256 digests before running binaries.
- **Decision:** Add `--min-score <0..100>` to `base ingest` (always writing JSON/Markdown/HTML
  reports before failing non-zero when `scorecard.overall < min_score` so CI artifacts and PR
  summaries remain inspectable on failure). Ship a zero-server Composite GitHub Action (`action.yml`)
  that downloads and SHA-256-verifies Base releases, enforces `base check` and `base sync --check`
  when `.base/base.toml` is present, enforces optional `min-score`, writes `$GITHUB_STEP_SUMMARY`,
  and optionally posts a sticky PR scorecard comment. Ship matching `scripts/install.sh` and
  `scripts/install.ps1` release installers verified against `SHA256SUMS.txt`.
- **Commits us to:** keeping CI enforcement, installer verification, and PR scorecard reporting
  stateless, verifiable, and self-contained inside repository files and GitHub Releases with zero
  telemetry or hosted runtime dependencies.

## D-034: Multi-repo fleet governance auditing via `base ingest --fleet`

- **Status:** accepted (2026-11-28)
- **Context:** Engineering leaders and AppSec teams rarely operate on a single repository; AI tool
  sprawl and ungoverned configs accumulate unevenly across dozens of repositories. Auditing repos one
  at a time obscures organization-wide Base coverage, harness adoption, and highest-risk targets.
- **Decision:** Add `--fleet` to `base ingest <dir>` to safely discover repository and standalone
  harness roots under `<dir>` (stopping recursion once a repo root is matched so nested test fixtures
  are never double-counted, and never following symlinks via `DirEntry::file_type`). Aggregate metrics
  into `FleetIngestion` (coverage %, average/min/max scores, grade distribution, harness adoption,
  and top organization risks), render filterable standalone HTML/Markdown fleet scorecards, and apply
  `--min-score` against `average_overall`.
- **Commits us to:** read-only, non-symlink-following workspace discovery that keeps fleet scans out
  of single-repo `--run` folders while giving org leaders an instant portfolio baseline.

## D-035: Deterministic tamper-evident compliance audit packets via `base log --export`

- **Status:** accepted (2026-11-28)
- **Context:** Compliance packs such as `soc2-delivery` produce rich local governance artifacts
  (hash-pinned packs, generated sync manifests, human `pass/fail` work verdicts, immutable approval
  files, and SHA-256 verifier receipts), but auditors and release approvers need one consolidated,
  verifiable packet they can inspect and archive without reading raw `.base/` directories.
- **Decision:** Add `--export <PATH>` (`.html`, `.json`, `.md`) to `base log [<slug>]`. When
  exported, Base re-verifies every vendored pack file against `config.packs` SHA-256 records and
  every generated surface against `config.generated`, collects human stage approvals, unresolved
  `.request` gates, work verdicts, and verifier check summaries (excluding raw command stdout/stderr
  to prevent secret leakage), computes SHA-256 digests over regular non-symlink artifact files in
  scope, and derives a canonical `root_digest`. Posture reports `verified` only when packs,
  surfaces, pending approvals, and verifiers all pass cleanly; any tampering, drift, or unresolved
  gate flips posture to `attention-required`.
- **Commits us to:** honest cryptographic posture verification with symlink/traversal guards,
  secret-minimized evidence metadata, and deterministic `root_digest` reproducibility.

## D-036: Separate first-class Gemini CLI and Antigravity adapters sharing `AGENTS.md` and `.agents/skills/`

- **Status:** accepted (2026-11-28)
- **Context:** Engineering teams using Google's coding tools operate both **Gemini CLI** (`.gemini/settings.json` with `BeforeTool`/`AfterTool`/`SessionStart`/`SessionEnd`, `.gemini/agents/*.md`, `GEMINI.md` / `context.fileName`) and **Antigravity** (`.agents/hooks.json` named-hook camelCase `PreToolUse`/`PostToolUse`/`SessionStart` with explicit `{"decision":"allow"}`/`injectSteps`, `.agents/rules/*.md`, `.agents/plugins/*/plugin.json`). Merging both into one target would misrepresent distinct hook protocols and file contracts; emitting both `AGENTS.md` and `GEMINI.md` at repository root would cause Antigravity to double-load root instructions.
- **Decision:** Model `gemini` and `antigravity` as two separate first-class targets enabled by default alongside `claude`, `codex`, `copilot`, and `cursor` (`requires-base = ">=0.5.0, <0.6.0"`). Share root `AGENTS.md` across `codex`, `gemini`, and `antigravity` by setting `"context": { "fileName": ["AGENTS.md", "GEMINI.md"] }` in `.gemini/settings.json`; share `.agents/skills/` across `codex`, `copilot`, `gemini`, and `antigravity`; emit `.gemini/agents/<id>.md` natively for Gemini CLI; and emit direct `.agents/hooks.json` workspace hooks for Antigravity while keeping Antigravity agent definitions as honest `advisory` guidance in `AGENTS.md` (avoiding global Antigravity plugin-name collisions) and keeping `session-end` `assisted` (`Stop` is turn-level). Extend `base __hook`, `.base/native/` overlays, `base check`, and `base ingest` / `--fleet` accordingly.
- **Commits us to:** 6-target default portability with zero double-loading of root rules, single-underscore `mcp_<server>_<tool>` aliases for both Gemini CLI and Antigravity, and honest fidelity/ingestion support across both ecosystems.

## D-037: Declarative `[security]` runtime guardrails and cross-target policy simulation

- **Status:** accepted (2026-11-29)
- **Context:** Base's built-in standing denial (`never-push-default-branch`) and stage-approval artifact protection (`plan-approval`) demonstrated portable `pre-tool` enforcement across all six adapters, but teams adopting Base also need declarative repository guardrails against reading secret files (`.env*`, `**/*.pem`), mutating sensitive paths (`infra/prod/**`, `.github/workflows/**`), running destructive commands (`terraform apply`, `rm -rf /`), and calling mutating tools on configured MCP servers — plus a fast CI way to dry-run and prove those rules before rollout.
- **Decision:** Add an optional `[security]` section (`protected-paths`, `deny-read-paths`, `deny-commands`, and `mcp.<server>` with `unrestricted | read-only | allowlist` modes and `allow-tools`/`deny-tools` globs) to `.base/base.toml` (`version = 2`, `requires-base = ">=0.6.0, <0.7.0"`). Evaluate all `[security]` rules inside a unified `evaluate_pre_tool` engine backed by linear-time path/tool globbing, traversal/symlink-aware repo-path normalization, quote-aware compound shell tokenization, wrapper/short-flag expansion, and Antigravity `call_mcp_tool` unwrapping. Compile read/write/shell/MCP hook matchers across supported targets alongside Claude `permissions.deny` and Codex `prefix_rule` defense-in-depth, document honest Cursor shell-only coverage (`beforeShellExecution`), and expose `base check --simulate <JSON_OR_PATH> [--expect allow|deny]` for deterministic dry-run policy proofs.
- **Commits us to:** honest per-target interception reporting (including Cursor's `beforeShellExecution` boundary), zero-dependency linear-time glob matching free of ReDoS, and dry-run simulation parity with live `base __hook pre-tool` execution.

## D-038: Canonical migration scaffolding, fleet baseline regression diffing, and `base doctor` diagnostics

- **Status:** accepted (2026-11-29)
- **Context:** Teams migrating existing `.claude/`, `.cursor/`, `.codex/`, `.github/`, `.gemini/`, and `.agents/` configurations need a safe, deterministic way to lift portable agents, skills, rules, and `permissions.deny` guardrails into `.base/canon/` and `.base/base.toml` without blind-mirroring generated files, clobbering packs, or losing unowned originals. Platform teams running `base ingest --fleet` in CI also need stateful regression diffing against saved snapshots, and developers onboarding new workstations need an authoritative self-diagnostic check (`base doctor`) that safely repairs missing global homes or sync drift.
- **Decision:** Introduce three cohesive capabilities for `v0.7.0` (`requires-base = ">=0.7.0, <0.8.0"`):
  1. **Canonical Migration Scaffolder (`base ingest --scaffold <DIR>` and `base start --migrate`):** Lift non-generated custom agents (`.md` and Codex `.toml`), skills (`SKILL.md` + portable sibling resources), and standalone custom rules into validated YAML-frontmattered `.base/canon/` definitions; rename skills that collide with adopted pipeline IDs to `<id>-skill`; keep root instructions merged via `.base/native/`; archive originals cleanly under `.base/native/migrated/`; and import valid `Read`/`Edit`/`Write`/`Bash` deny permissions into `[security]` rules while reporting unmapped rules.
  2. **Fleet Baseline Regression Diffing (`base ingest <dir> --fleet --baseline <SNAPSHOT> [--fail-on-regression]`):** Deserialize prior `FleetIngestion` JSON snapshots, compute per-repo and fleet-level score/coverage deltas (`regressed`, `improved`, `added`, `removed`), surface diffs in JSON, Markdown, HTML scorecards, and `action.yml`, and fail CI when regressions occur.
  3. **Operator Health & Repair (`base doctor [--fix]`):** Diagnose 4 environment checks (`cli-version`, `base-on-path`, `git-tooling`, `global-home`) plus 7 repository checks (`project-config`, `packs-integrity`, `canon-composition`, `sync-drift`, `work-and-state`, `git-branch`, `security-and-hooks`), and optionally initialize missing global homes or apply non-forced `base sync` repairs with `--fix`.
- **Commits us to:** symlink-safe, schema-validated migration scaffolding without overwriting existing canon or losing source bytes, backwards-compatible `FleetIngestion` snapshot deserialization, and non-destructive `base doctor --fix` remediation.

## D-039: Evidence-gated approvals, content-bound requests/verifiers, HMAC-SHA256 signing, and CI release gate mode

- **Status:** accepted (2026-11-29)
- **Context:** Before `v0.8.0`, stage-approval records (`base approve`) and work-item closure (`base work move <id> done --verdict pass`) were trusted-working-copy workflow controls with self-asserted `by` fields and no mechanical link to `.request` bytes or passing `base verify` evidence. An operator or pipeline could approve a stage gate even if the required verifier had never run (or had failed on its latest attempt), and a compliance reviewer could not detect whether an approval artifact had been edited out-of-band after creation or tied to a modified `.request` prompt.
- **Decision:** Introduce evidence-bound approvals and cryptographic signing for `v0.8.0` (`requires-base = ">=0.8.0, <0.9.0"`):
  1. **Evidence-gated approvals & work verdicts:** Add optional `require-verifier = "<suite>"` to `StageApproval` entries in `.base/base.toml`, validated against composed `Canon.verifiers`. `base approve <run> <gate> [--require-verifier <suite>]` (on approval, allowing `--deny` when checks fail) and `base work move <id> done --verdict pass --run <slug> --require-verifier <suite>` block unless the **latest** verifier report for `<suite>` in `.base/runs/<slug>/evidence/verifications/` passed with all checks passing (rejecting stale prior passes after a newer failure).
  2. **Content-bound approval records:** `base approve` records `- request-sha256`, `- required-verifier`, `- evidence-path`, `- evidence-sha256`, and `- git-head` (when in a Git repo), binding the decision to exact on-disk request and proof bytes without following symlinks or reparse points.
  3. **Zero-dependency RFC 2104 HMAC-SHA256 signing & `base log --verify`:** Add `base approve --sign [--key-file <PATH>]` and `base log --verify [--key-file <PATH>] [--require-signed]`, using pure-Rust RFC 2104 HMAC-SHA256 over a canonical newline-delimited payload (`signature-alg: hmac-sha256`) and constant-time comparison, loading secrets from `--key-file` (regular file, >=16 bytes) or `BASE_SIGNING_KEY`. Expose CI release-gate inputs (`doctor`, `verify-log`, `require-signed`, `signing-key`, `audit-packet-path`) and outputs (`audit-posture`, `root-digest`) in `action.yml`.
- **Threat-model boundary:** HMAC-SHA256 uses a shared symmetric secret between signer and verifier: it proves possession of that secret and detects any post-signing modification of bound fields, requests, or verifier evidence, but any CI runner or principal holding the same secret can also produce valid MACs. Multi-party asymmetric non-repudiation (Ed25519/Sigstore) remains compatible with the versioned `signature-alg` field for future work.
- **Commits us to:** chronological latest-pass verifier enforcement (never falling back past a newer failure), cross-gate replay rejection (`approval_path -> gate.id`), deterministic HTML/Markdown/JSON audit verification (`base log --verify`), and preserving legacy unsigned-approval verification alongside `--require-signed` strict enforcement.

## D-040: Pack source provenance, update checking, `base sync --diff` previews, shell completions, and `base-packs v1.2.0`

- **Status:** accepted (2026-11-29)
- **Context:** As teams vendor packs from Git repositories (`smithdak/base-packs`) and maintain non-trivial generated surfaces across six harnesses, three day-to-day ergonomic gaps remained before `v1.0.0`: (1) re-typing long `--from <url>` flags to check whether adopted packs have newer releases or modified content, (2) previewing exact line-level changes before overwriting or cleaning generated harness files with `base sync`, and (3) first-class shell tab completion for all 15 CLI subcommands without manual setup.
- **Decision:** Introduce four workflow improvements in `v0.9.0` (`requires-base = ">=0.9.0, <0.10.0"`):
  1. **Pack provenance & `base adopt [<pack>] --check-updates`:** Add optional validated `source` and `ref` fields on `PackRecord` in `.base/base.toml`, persisted on `--from` adoption/upgrades (and reused automatically when `--from` is omitted on later `--check-updates` or `--upgrade` runs), plus `validate_pack_provenance` / `--` separator hardening against Git option injection and per-source clone caching.
  2. **Unified & binary diff previews (`base sync --diff`):** Refactor `synchronize` to support read-only `synchronize_impl(..., include_diff)` computing CRLF-normalized pure-Rust unified diffs (with bounded LCS and fallback replacement hunks) alongside binary size diffs without modifying disk or holding an exclusive lock.
  3. **Shell completions (`base completions <shell>`):** Generate Bash, Elvish, Fish, PowerShell, and Zsh completion scripts dynamically from the Clap definition via `clap_complete`, runnable outside any repository (`--json` supported).
  4. **Expanded official pack catalog (`smithdak/base-packs v1.2.0`):** Publish `incident-response` (`1.0.0`) and `release-engineering` (`1.0.0`) packs alongside `security-review`, `soc2-delivery`, and `pr-governance`.
- **Commits us to:** backwards-compatible optional `PackRecord` provenance deserialization, non-mutating `base sync --diff` execution parity with `base sync`, and multi-pack namespace isolation across `base-packs`.

## D-041: v1.0.0 General Availability contract freeze and multi-channel distribution

- **Status:** accepted (2026-11-29)
- **Context:** After shipping layered canon composition (`v0.2`–`v0.4`), zero-setup repo/fleet governance scorecards & HTML audit packets (`v0.5`), declarative `[security]` guardrails & simulation (`v0.6`), canonical migration & `base doctor` (`v0.7`), content-bound & HMAC-SHA256 signed approvals & `base log --verify` (`v0.8`), and Git pack provenance, `base sync --diff`, & shell completions (`v0.9`), Base's schemas, CLI verbs, hook protocol, and verification semantics are ready for a long-term SemVer 1.0 General Availability commitment.
- **Decision:** Freeze the `1.x` contract and ship `v1.0.0` GA across multi-channel installers:
  1. **SemVer `1.x` Compatibility Contract (`requires-base = ">=1.0.0, <2.0.0"`):** Lock `.base/base.toml` schema `version = 2`, canonical frontmatter schemas, hook protocol `1` (`pre-tool`, `policy`), the canonical HMAC-SHA256 v1 signing payload, and all 15 CLI verbs plus their top-level `--json` output keys as backwards-compatible across all `1.x` releases. Any incompatible schema, CLI, or hook change requires `2.0.0`.
  2. **Floating GitHub Action Major Tag Policy:** Publish the floating **`v1`** major tag alongside immutable `v1.0.0` so workflows adopting `smithdak/base@v1` receive backward-compatible `1.x` updates, while leaving **`v0`** pinned at `v0.9.0` so pre-1.0 workflows are never silently crossed over a major version boundary. Update [`action.yml`](../action.yml) and `smithdak/base-packs` CI to `@v1`.
  3. **Multi-Channel Binary Distribution & Upgrade Bridge:** Distribute `v1.0.0` via Homebrew (`Formula/base.rb`), Scoop (`bucket/base.json`), and WinGet 1.6 manifests (`winget/smithdak.Base*.yaml`) in [`smithdak/homebrew-tap`](https://github.com/smithdak/homebrew-tap) verified against live release `SHA256SUMS.txt` digests, alongside `scripts/install.sh`, `scripts/install.ps1` (env-var parity and strict tag validation), `cargo-binstall`, and `CHANGELOG.md`-inclusive `Cargo.toml` packaging. Document the safe `>=0.x.0, <2.0.0` bridge step in [`UPGRADING.md`](UPGRADING.md) so active hooks remain live during major-version upgrades.
- **Commits us to:** Additive-only evolution within `1.x`, automated regression tests in `tests/cli.rs` guarding legacy `v0.2`–`v0.9` config parsing, hook protocol `1`, and `--json` output keys, and maintaining `v0` vs. `v1` major tag separation.

## D-042: v1.0.1 security, signed verifier receipts, and fail-closed hook hardening

- **Status:** accepted (2026-11-29)
- **Context:** Independent external adversarial audits of `v1.0.0` (`smithdak/base @ 8f54706`) on Linux and Windows confirmed clean build/test hygiene and strong core crypto/path foundations, while identifying exploitable gaps in the evidence, hook-failure, and path-normalization guarantees: unauthenticated self-dated verifier receipts could shadow newer failures and earn HMAC signatures, `pre-tool` errored/panicked open on multibyte UTF-8 paths or invalid JSON on three targets, nested `.git` directories or editable `.base/base.toml` weakened project `[security]` scoping, non-`main` default branches (`master`, etc.) missed onboarding defaults, non-shell interpreters / ADS / short names bypassed hook regex checks, and CI workflows lacked SHA pinning or build provenance attestations.
- **Decision:** Harden `v1.0.1` within the backwards-compatible `1.x` surface (`requires-base = ">=1.0.0, <2.0.0"`):
  1. **Authenticated & monotonic verifier receipts (`base verify --sign`):** Stamp verifier receipts with repository-monotonic `sequence`, `git_head`, and `suite_sha256`, compute canonical `base-verifier-v1` HMAC-SHA256 signatures when `--sign [--key-file]` or `BASE_SIGNING_KEY` is provided, sanitize `BASE_SIGNING_KEY` from verifier/policy child environments, reject future-dated (`> now + 5m`) receipts, and fail `base log --verify --require-signed` unless every verifier receipt binding an approval is validly signed.
  2. **Authenticated stage gates & control-plane protection:** Refuse `base approve` inside agent session environments unless `--sign` is present, verify `request-sha256` against the `.request` file inside `pending_gate_reason`, lock responded `.request` files and `.base/`/`adapter` control-plane paths against agent edits, write approvals/verifiers/sync outputs atomically, and fail closed with target-native denials (including Claude `"onFailure": "block"` and panic containment).
  3. **Three-pass project discovery, default-branch detection, & hardening:** Prefer enclosing `.base/base.toml` and `.base/` over nested `.git` directories, auto-detect repository default branches (`origin/HEAD`, local branch, `init.defaultBranch`) on fresh init/start, warn on mismatch in `base doctor`, normalize Windows ADS (`:stream`) and trailing dots/spaces without panicking on UTF-8 boundaries, preserve `[[packs]].ref` on `--upgrade` while restricting `git` protocols to HTTPS/SSH/file/HTTP(user) in batch mode, and downgrade Cursor's shell-only artifact gate to `partial-hook`.
  4. **Supply-chain & Action hardening:** Pin GitHub Actions to full commit SHAs, add release `verify` + build provenance attestations (`actions/attest-build-provenance`), resolve `version: latest` in `action.yml` to the `v1.*` major release track, and enforce `require-signed` implies `verify-log`.
- **Commits us to:** Signed verifier receipts (`base-verifier-v1`) under `--require-signed`, fail-closed pre-tool hook error containment across targets, honest `partial-hook` Cursor stage-gate reporting, and strict non-regression across all `v1.0.x` adversarial regression suites.

## D-043: Condense external and spec positioning onto three pillars — workflows, guardrails, and proof

- **Status:** accepted (2026-12-02)
- **Context:** Top-level messaging across `README.md`, `docs/SPEC.md`, `docs/README.md`, and `website/index.html` listed 6–8 internal canon nouns (`rules, agents, skills, pipelines, policies, verifiers, knowledge, and state`) with inconsistent subsets across files. Mixing abstraction levels made the mental model harder to grasp and caused drift whenever new capabilities (`[security]`, `attest`, `[mcp]`, `[scm]`) landed.
- **Decision:** Standardize top-level positioning onto three outcome-oriented pillars — **workflows** (agents, skills, pipelines, knowledge, multi-session work & handoff state), **guardrails** (rules, `[security]`, `[mcp]`, sandboxes, `[scm]` rulesets, lifecycle hooks, approval gates), and **proof** (verifiers, session flight recorder, signed approvals, in-toto/DSSE change receipts, population reconciliation) — while preserving the exact eight canon kinds in reference docs (`docs/CANON.md`, `docs/SPEC.md §3`).
- **Commits us to:** Consistent three-pillar framing across `README.md`, `docs/SPEC.md`, `docs/README.md`, `website/index.html`, `Cargo.toml`, and `action.yml`.

## D-044: Schema `version = 3` separates authored intent (`.base/base.toml`) from machine hashes (`.base/base.lock`)

- **Status:** accepted (2026-12-02)
- **Context:** In schema `version = 2`, machine-written SHA-256 maps (`[packs.files]` and `[generated]`) occupied the majority of `.base/base.toml`, causing frequent merge conflicts across branches whenever teams synced generated surfaces or upgraded packs.
- **Decision:** Introduce schema `version = 3` (`requires-base = ">=2.0.0, <3.0.0"`), keeping `.base/base.toml` strictly human-authored intent (`targets`, `default_branch`, `gates`, `[security]`, `[trust]`, `[mcp]`, `[scm]`, `[context]`, and `[[packs]]` declarations) and storing all pack file digests, pack signature provenance, and generated surface hashes in an atomically written, control-plane-protected `.base/base.lock` (`version = 1`). Keep legacy `version = 2` repositories readable and provide `base upgrade [--check] [--dry-run]` to migrate atomically.
- **Commits us to:** Rejecting inline `[generated]` or `[packs.files]` in `version = 3` `base.toml`, protecting `.base/base.lock` in `base __hook pre-tool`, auditing lockfiles in `base log` and `base ingest`, and maintaining a clean `v1.x -> v2.0` upgrade path.

## D-045: Canonical Capability IR, path-scoped rules, context budgets, declarative MCP, and sandbox compilation

- **Status:** accepted (2026-12-02)
- **Context:** Hardcoding volatile harness tool strings across `render.rs`, `check.rs`, and `hook.rs` created adapter sprawl; always-on root instruction files risked context-window bloat as packs stacked; teams duplicated MCP server configs across six harnesses despite Base already enforcing `[security.mcp]`; and local shell-parsing hooks alone cannot substitute for OS/harness sandboxes.
- **Decision:** Introduce a canonical Capability IR (`src/capability.rs`: `fs.read`, `fs.write`, `shell.exec`, `git.push`, `mcp.call`, `net.fetch`, `web.search`) and declarative adapter profiles; add optional `paths:` globs on canonical rules compiling natively to `.claude/rules/<id>.md`, `.cursor/rules/<id>.mdc`, and `.github/instructions/<id>.instructions.md` (with honest advisory scope on `AGENTS.md`); audit always-on context token budgets in `base check` against `[context].max-always-on-tokens`; amend `D-015` to allow secret-free declarative `[mcp.<server>]` definitions (`env-vars` names only, never literal secrets) compiled across Claude, Cursor, Copilot/VS Code, Gemini CLI, and Codex; and compile `[security.sandbox]` postures natively to Claude settings and Codex `config.toml`.
- **Commits us to:** Rejecting literal secrets in `[mcp]` configs, reporting honest `native` vs. `advisory` fidelity per target for scoped rules/MCP/sandboxes, and never emitting MCP/Codex config files unless declared.

## D-046: Hook Protocol `2` session flight recorder and multi-worktree/session state

- **Status:** accepted (2026-12-02)
- **Context:** Single-slot `.base/state/current-work` assumed one active agent stream per checkout, creating friction for parallel worktrees and subagent swarms, while creating DSSE change receipts required manually passing harness and check flags.
- **Decision:** Bump hook capabilities to protocol `2` (`["pre-tool", "policy", "observe", "trust-v2"]`) and add fail-open `base __hook observe --target <target>` wired to `PostToolUse`/`AfterTool`/`afterShellExecution` on schema v3 repos with active hooks, appending secret-free tool/capability/path telemetry to `.base/runs/<slug>/session.jsonl`. Extend `base state` with `--session <ID>` (or `BASE_SESSION`), `base state set <id> --run <slug>`, and `base state list`, storing isolated sessions under `.base/state/sessions/<id>/` while preserving the default slot.
- **Commits us to:** Zero-secret flight-recorder logs, strictly fail-open post-tool observation, symlink-safe session directories, and backward compatibility with protocol `1` probes.

## D-047: Unified asymmetric Ed25519 DSSE proof graph and signed capability-checked packs

- **Status:** accepted (2026-12-02)
- **Context:** Having symmetric HMAC-SHA256 for `.base/runs/` approvals/verifiers alongside asymmetric Ed25519 DSSE for `base attest` created two disconnected trust models, and vendored packs could execute hook/verifier commands without declared capability manifests or cryptographic signatures.
- **Decision:** Unify `base verify --sign`, `base approve --sign`, `base log --verify`, and `base attest` on asymmetric Ed25519 in-toto/DSSE (`ed25519-dsse` with companion `.dsse.json` statements, auto-detected alongside legacy `hmac-sha256`), scrub `BASE_ATTEST_KEY` from verifier child environments, add `base attest create --run <slug>` to auto-harvest verifiers/approvals/`session.jsonl`, and introduce declarative `[trust]` policy in `.base/base.toml`. Add optional `capabilities` declarations in `pack.md`, `base pack sign` (`pack.dsse.json`), `base pack check --public-key --require-signed`, and `base adopt` capability + signature enforcement recorded in `.base/base.lock`.
- **Commits us to:** Cryptographic identity separation between verifier issuers, approvers, and pack authors, offline verification via `[trust].trusted-keys`, and strict rejection of undeclared pack executables or post-signing pack modifications.

## D-048: Forge/SCM ruleset compilation, drift checking, and fleet GitOps/reconciliation

- **Status:** accepted (2026-12-02)
- **Context:** Local `never-push-default-branch` hooks cannot enforce server-side Git branch protection, and enterprise fleet operators need actionable remediation plans and multi-repo population completeness proofs without standing up a hosted database.
- **Decision:** Add declarative `[scm]` contracts to `.base/base.toml` plus `base scm export` (compiling GitHub Repository Ruleset JSON) and `base scm check [--repo | --snapshot]` (drift-checking branch protection, bypass actors, required reviews, stale review dismissal, code owners, and required status checks). Extend `base ingest --fleet` with `--remediate` (prioritized GitOps command plans) and `base attest reconcile` with `--fleet <DIR>` (org-wide population reconciliation packets in JSON/Markdown/HTML), and update `action.yml` to `v2`.
- **Commits us to:** Keeping server-side SCM governance and multi-repo compliance proofs zero-server, offline-testable via snapshots, and honestly reported.

## D-049: Outcomes become the fourth pillar, with git-native telemetry

- **Status:** proposed (2026-12-02, pending G1)
- **Context:** v2.0 measures conformance — sprawl, portability, governance — but nothing answers whether agent-assisted delivery actually worked, what it cost, or whether the operating model is improving. Hook Protocol `2` already records secret-free `session.jsonl`, and nothing reads it back. Adoption also stalls without evidence of value: a governance scorecard proves tidiness, not delivery.
- **Decision:** Add **Outcomes** as the fourth pillar and make `base.event/v1` telemetry first-class and git-native. Events are append-only NDJSON under `.base/observe/`, aggregated into deterministic rollups, and reported through `base observe` as `base.metrics/v1` descriptors that are `ok` or `inconclusive`. Events are deny-by-default: no content, prompts, command strings, output, secrets, or absolute paths. New repositories created by `base start`/`init --project` default `[observe].enabled = true`; upgraded repositories default `false` and require explicit opt-in. Until an external fleet exists, outcome studies are repository-local (this repository plus synthetic fixtures) and labelled as such.
- **Commits us to:** Content-free event schemas enforced by a redaction corpus, fail-closed redaction, no hosted dependency for telemetry, `inconclusive` over guessed values, and outcome metrics that never gate a release before the G2 agreement study.

## D-050: The fleet control plane is optional, self-hosted, and git-backed

- **Status:** proposed (2026-12-02, pending G1)
- **Context:** `base ingest --fleet` can walk a local directory, but organizations need posture across repositories they do not have cloned, trend over time, and remediation that lands as reviewable pull requests. A hosted database would break Base's portability and trust model — the same property that makes the proof graph credible.
- **Decision:** `base fleet` reads organizations through the GitHub API (via `gh` when present, otherwise a scoped token), caches locally, and commits signed snapshots for trend. Remediation is plan-first: `--plan` emits a machine-readable campaign, and `--apply` requires an explicit flag, a PR cap, a scoped token, and produces a receipt. Org policy is a versioned pack adopted by pinned reference, compared with `base fleet policy --check`; there is no hidden central state. A hosted dashboard, if ever offered, is a read-only projection of git artifacts.
- **Commits us to:** No required server, tokens read only from the environment, read-only fleet mode by default, dry-run remediation by default, and every fleet write cryptographically receipted.

## D-051: Supervisor mode amends D-006 — Base may supervise a loop it does not own

- **Status:** proposed (2026-12-02, pending G1) — amends D-006
- **Context:** D-006 correctly established that the harness owns model inference and Base is plumbing. But gates, budgets, and evidence cannot be enforced from outside a loop that Base does not control, and v2.0's hook protocol, session state, and runner-agnostic CLI make supervision practical. The product gap is not inference; it is enforced, measured delivery.
- **Decision:** Add `base run`, a **supervisor** that spawns a declared runner (`base.runner/v1`), streams `base.event/v1`, applies gates and risk tiers, enforces `[budget]` caps, and writes a receipt. Base MUST NOT contain model inference, prompt construction, or provider integrations. A run cannot start without at least one budget cap; the kill switch is mandatory and always produces an `aborted` receipt. Harness adapters stay replaceable, including DSH as the reference runner.
- **Commits us to:** No model code in Base, budget-capped runs only, kill and stall always receipted, resume idempotent by event id, and the harness remaining a swappable dependency rather than a platform lock-in.

## D-052: Schema v4 and the adapter-class taxonomy (`render` / `hook` / `runtime`)

- **Status:** proposed (2026-12-02, pending G1)
- **Context:** v3.0 adds five config sections, and the seventh target (DSH) is not a file-rendering harness: it can read canon at execution time. Treating every target as a render target invites a maintenance treadmill — six adapters already account for the largest volatile surface in the codebase.
- **Decision:** Introduce schema `version = 4` with `[observe]`, `[fleet]`, `[run]`, `[budget]`, and `[registry]`, additive and optional, `requires-base = ">=3.0.0, <4.0.0"`. Classify adapters as `render` (compile to managed files), `hook` (lifecycle binding), or `runtime` (harness consumes `base canon export --json` with a rendered fallback). Forbid hand-written adapters for new targets: a target must pass the conformance suite for its declared class.
- **Commits us to:** Additive atomic migration via `base upgrade --to 4`, schema v3 repositories remaining valid, honest per-surface fidelity for every class, and a hard gate against adapter sprawl.

## D-053: Verification-first release gates

- **Status:** proposed (2026-12-02, pending G1)
- **Context:** Autonomous improvement is bounded by the strength of the verifier, and v2.0's strongest surfaces are also its least adversarially tested: a 5,800-line hook parser with no fuzzing, six adapters with no differential fixtures, and an ingest scorer with no calibration. Shipping v3.0 on the existing 177 tests alone would let agent throughput outrun the checks.
- **Decision:** Make verification strength a release gate: mutation score ≥ 80% on `config`, `capability`, `integrity`, and `pack`; 100k fuzz executions with zero crashes for pre-tool and observe hooks; golden conformance fixtures for all seven targets; explicit performance budgets; and the eight contract conformance tests C1–C8 **committed at G1 and green before G5**. Every fixed bypass becomes a permanent regression seed.
- **Commits us to:** No release below the mutation threshold, a fuzz corpus that only grows, conformance fixtures stamped with a verified-as-of date, and benchmark regressions treated as failures rather than observations.

## D-054: Contract revision 2 after independent adversarial review

- **Status:** accepted (2026-12-02), pre-G1
- **Context:** An independent reviewer audited contract rev 1 against `SPEC.md`, `ADAPTERS.md`, `src/cli.rs`, and `src/config.rs` and found seven blockers and five major defects: a G1 bar that required tests for code not yet built; a `requires-base` trap that made every v2/v3 repository unreadable under Base 3.0; closed attribute sets that contradicted mandatory path normalization and truncation; unsigned metric events that let a supervised agent fabricate `verified_change_rate`; three conflicting runner descriptor field sets; ambiguous DSSE scope with no anti-rollback; a metric with no request event and an unrepresentable grouped metric; and an export schema that would have broken the spec tether.
- **Decision:** Revise the contract to rev 2: reframe §10 as a test commitment (frozen at G1, green before G5); rewrite `requires-base` in `upgrade --to 4` and make the compatibility matrix explicit; add `session.tool.path` and a reserved `truncated` envelope field; gate metric-bearing events on resolvable signed receipts and introduce the observe spool; pin DSSE PAE/payload types/`keyid` and add `index_version`/`previous_sha256` anti-rollback; add `approval.request`, grouped metric descriptors, and required `work_item` on run/verifier/approval events; unify the runner descriptor on `[run.runners.<name>]` with kebab-case keys, map runner exit codes to `base run`'s 0/1/2, and make `[budget]` the single cap source; adopt RFC 8785 JCS for ids and permit backfill ordering; and defer the field-proven registry score to v3.1 because it requires central aggregation.
- **Commits us to:** Frozen contract rev 2 at G1, `W-0073` deferred out of v3.0, C1–C8 ownership recorded in the contract, and every future contract change carrying its own ADR and tests.

## D-055: Metrics report diagnostics clarified against implementation

- **Status:** accepted (2026-12-02), contract rev 3
- **Context:** The G1 contract listed report diagnostics (`dropped_events`, `unparsed_lines`, `duplicate_events`) that the metrics computation cannot observe: dropping, parsing failures, and de-duplication happen at ingest, where the store already reports them. The corpus backfill also exposed a missing signal — `verified_change_rate` counts every done item, including items with no retained verifier receipt, and a reader could mistake absence of evidence for a failed check.
- **Decision:** The metrics report carries `self_asserted_events`, `orphan_events`, and the new additive `items_without_evidence`; ingest-level counts remain on the `observe ingest` report. `items_without_evidence` stays in the denominator but is always displayed next to the rate.
- **Commits us to:** additive-only report fields within `base.metrics.report/v1`, the diagnostics line in text/HTML output, and no silent reinterpretation of missing evidence as failure.
- **Addendum:** contract rev 3 also adds `receipt_sha256` to `approval.decision`; the corpus backfill proved the attribute was required by the binding rule but missing from the closed set. The two rejected approval events were re-ingested after the fix.

## D-056: Outcome metrics remain advisory until the receipted corpus is representative

- **Status:** accepted (2026-12-02), G2
- **Context:** G2 approved the Observe layer with `verified_change_rate = 0.0204` over 49 done items, of which 48 have no receipt-bound verifier evidence. The number is an accurate measure of evidence coverage, but treating it as a delivery verdict would punish the past for not having instrumentation that did not exist. Conversely, gating on it now would let a sparse corpus masquerade as quality.
- **Decision:** Outcome metrics are advisory — reported, reviewed, and never release-gating — until the corpus contains at least 20 done items with receipt-bound verification and `items_without_evidence` is below 20% of the window. Lifting the advisory label requires a recorded decision at or before G5, not an implicit drift.
- **Commits us to:** keeping the advisory label visible in reports and docs, never suppressing `items_without_evidence`, and re-evaluating at G5 with the then-current corpus.
