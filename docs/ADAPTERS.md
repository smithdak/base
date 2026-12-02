# Adapter surfaces and fidelity

Surface selection was verified against official product documentation on 2026-12-02. Harness
surfaces are volatile; re-verify this mapping before changing an adapter contract.

The six `render`/`hook` targets are tabulated below. **DSH** is the seventh target and the first
`runtime` adapter, so it is specified separately (runtime targets read canon through a live
interface rather than compiled files).

| Canon kind / surface | Claude Code | Codex | GitHub Copilot | Cursor | Gemini CLI | Antigravity |
|---|---|---|---|---|---|---|
| global rules | `CLAUDE.md` | `AGENTS.md` | `.github/copilot-instructions.md` | `.cursor/rules/base.mdc` | `AGENTS.md` (via `.gemini/settings.json`) | `AGENTS.md` (shared) |
| path-scoped rules (`paths:`) | `.claude/rules/<id>.md` (`native`) | `AGENTS.md` (`advisory`) | `.github/instructions/<id>.instructions.md` (`native`) | `.cursor/rules/<id>.mdc` (`native`) | `AGENTS.md` (`advisory`) | `AGENTS.md` (`advisory`) |
| agents | `.claude/agents/<id>.md` | `.codex/agents/<id>.toml` | `.github/agents/<id>.agent.md` | `.cursor/agents/<id>.md` | `.gemini/agents/<id>.md` | `AGENTS.md` (`advisory`) |
| skills | `.claude/skills/<id>/` | `.agents/skills/<id>/` | `.agents/skills/<id>/` | `.cursor/skills/<id>/` | `.agents/skills/<id>/` | `.agents/skills/<id>/` |
| pipelines | `.claude/skills/<id>/SKILL.md` | `.agents/skills/<id>/SKILL.md` | Agent Skill for CLI/cloud plus `.github/prompts/<id>.prompt.md` for VS Code | `.cursor/skills/<id>/SKILL.md` | `.agents/skills/<id>/SKILL.md` | `.agents/skills/<id>/SKILL.md` |
| policies & flight recorder | `.claude/settings.json` | `.codex/hooks.json` | `.github/hooks/base.json` | `.cursor/hooks.json` | `.gemini/settings.json` | `.agents/hooks.json` |
| `[mcp]` servers (optional) | `.mcp.json` (`native`) | `.codex/config.toml` (`native`) | `.vscode/mcp.json` (`native`) | `.cursor/mcp.json` (`native`) | `.gemini/settings.json` (`native`) | `AGENTS.md` (`advisory`) |
| `[security.sandbox]` (optional) | `.claude/settings.json` (`native`) | `.codex/config.toml` (`native`) | `.github/copilot-instructions.md` (`advisory`) | `.cursor/rules/base.mdc` (`advisory`) | `AGENTS.md` (`advisory`) | `AGENTS.md` (`advisory`) |
| default-branch guard | permission deny + `PreToolUse` | `PreToolUse` + project rules as defense in depth | `PreToolUse` repository hook | `beforeShellExecution` repository hook | `BeforeTool` repository hook | `PreToolUse` workspace hook |
| artifact stage gate | `PreToolUse` repository hook | trusted `PreToolUse` repository hook | `PreToolUse` repository hook | `beforeShellExecution` repository hook | `BeforeTool` repository hook | `PreToolUse` workspace hook |
| verifiers | `base verify` instruction | `base verify` instruction | `base verify` instruction | `base verify` instruction | `base verify` instruction | `base verify` instruction |
| knowledge/state | instruction pointers + multi-session context | instruction pointers + trusted session context | instruction pointers + session context | instruction pointers + session context | instruction pointers + session context | instruction pointers + session context |
| Forge/SCM (`[scm]`) | `base scm export` / `base scm check` compile and verify authoritative GitHub Repository Rulesets across all targets | — | — | — | — | — |

Codex, GitHub Copilot, Gemini CLI, and Antigravity share `.agents/skills/`, and Codex, Gemini CLI,
and Antigravity share `AGENTS.md`. Base owns every shared generated path once.
`.gemini/settings.json` sets `"context": { "fileName": ["AGENTS.md", "GEMINI.md"] }` so shared
workspaces do not emit duplicate `GEMINI.md` files alongside `AGENTS.md`. A shared pipeline records
the actual runtime (`codex`, `copilot`, `gemini`, or `antigravity`) instead of baking one target into
another. Pipeline and standalone skill IDs therefore cannot collide.

## DSH (runtime target)

DSH consumes composed canon through `base canon export --json` via its integration. When that
integration is absent, Base degrades to the shared `AGENTS.md` + `.agents/skills/` fallback, which
DSH reads natively. Reported as `class = "runtime"` in the export.

| Canon kind / surface | DSH | Fidelity |
|---|---|---|
| root instructions | `AGENTS.md` (shared) | `native` |
| path-scoped rules (`paths:`) | `AGENTS.md` (inline, scope noted) | `advisory` |
| agents | `AGENTS.md` role contracts | `advisory` |
| skills | `.agents/skills/<id>/` | `native` |
| pipelines | `.agents/skills/<id>/SKILL.md` | `native` |
| lifecycle policies & hooks | no native hook surface; prose fallback | `assisted` |
| `[mcp]` servers | not compiled | `advisory` |
| `[security.sandbox]` | not compiled | `advisory` |
| default-branch guard | prose fallback only | `advisory` |
| artifact stage gate | prose fallback only | `assisted` |
| verifiers | `base verify` instruction | `assisted` |
| Forge/SCM (`[scm]`) | `base scm export` / `base scm check` | shared |

Verified against the installed DSH `0.2.2-rc.5` documentation on 2026-12-02: the local skill
provider scans `<projectRoot>/.agents/skills` (rank 200) and `<projectRoot>/.dsh/skills` (rank 100),
and the instruction chain reads root `AGENTS.md`. DSH has no harness-native lifecycle hook surface
wired by this adapter, so policies stay `assisted`.

## Fidelity vocabulary

`base check` reports an output profile and scope for every surface, plus one of these fidelity
values:

- `native`: the definition is rendered to a documented first-class product surface.
- `native-hook`: a documented lifecycle hook invokes Base, subject to the row's runtime/trust
  prerequisite.
- `partial-hook`: a native lifecycle binding exists, but the product does not cover the policy's
  complete declared event/tool domain.
- `hybrid-hook`: the hook mechanically blocks while approval is pending; denial-to-abort routing is
  still a behavioral pipeline contract.
- `assisted`: Base emits an executable instruction or behavioral fallback but cannot bind the full
  lifecycle contract.
- `advisory`: prose is the only available binding.

These are adapter-fidelity terms, not security certifications.

## Target profiles

- **Claude Code:** custom agents, project skills, and project hooks are native. Read-only access
  maps to subagent plan mode. The generated pre-tool hook inspects Bash/file/MCP events. A
  compatible `base` executable must be on `PATH`; `base check` can probe that prerequisite but
  cannot prove a separately launched environment will preserve it.
- **Codex:** subagents, Agent Skills, and `.codex/hooks.json` are native. Project hooks run only
  after the exact hook definition is trusted through `/hooks` (or deployed as managed policy).
  Base maps `session-start`, `pre-tool-use`, and `post-tool-use` directly. Canonical `session-end`
  stays `assisted` because Codex exposes turn-level `Stop`, not an equivalent session-end event.
  Codex does not invoke tool hooks for every hosted tool. Pre/post-tool policies are `native-hook`
  only when their `match-tools` entries are limited to `Bash`, `apply_patch`, or `mcp__*` names;
  an empty or broader matcher is reported as `partial-hook` and retains its behavioral fallback.
  `.codex/rules/base.rules` is a narrow defense-in-depth rule for common explicit refspecs, not the
  primary guard.
- **GitHub Copilot:** `.github/agents` custom agents, Agent Skills, and repository hooks are native
  to their documented product profiles. `.github/prompts` is a VS Code prompt-file surface; it is
  not presented as a Copilot CLI/cloud pipeline. Base uses PascalCase lifecycle events so payloads
  use Claude-compatible snake_case fields. The hook file applies to Copilot CLI/cloud; host hook
  timeouts are always fail-open. A live Copilot CLI 1.0.72 probe on 2026-07-20 exposed the built-in
  GitHub MCP namespace as `github-mcp-server-*`; Base maps canonical `mcp__github__*` globs to that
  namespace. Other canonical `mcp__<server>__*` globs are `partial-hook` for Copilot until an
  explicit server-name mapping exists.
- **Cursor:** `.cursor/rules/base.mdc` (`alwaysApply: true`), `.cursor/agents/<id>.md` custom
  subagents, `.cursor/skills/<id>/SKILL.md` skills and pipelines, and `.cursor/hooks.json` (`version: 1`)
  are native. Cursor subagent frontmatter has no portable filesystem sandbox field, so non-inherit
  access postures (`read-only` / `workspace-write`) are recorded as explicit behavioral instructions.
  Lifecycle policies map `session-start` to `sessionStart`, `pre-tool-use` to
  `beforeShellExecution`, `post-tool-use` to `afterShellExecution`, and `session-end` to
  `sessionEnd`, with `failClosed: true` emitted for standing/fail-closed guards. Because
  `beforeShellExecution` and `afterShellExecution` intercept shell execution rather than arbitrary
  file/MCP tools, `match-tools` policies (and `stage-approval` gates) are reported as
  `partial-hook` unless limited solely to `Bash`, retaining their prose fallback in
  `.cursor/rules/base.mdc`.
- **Gemini CLI:** shared `AGENTS.md` (loaded via `context.fileName: ["AGENTS.md", "GEMINI.md"]` in
  `.gemini/settings.json`), `.gemini/agents/<id>.md` subagents (YAML `tools` translated to Gemini tool
  names: `run_shell_command`, `read_file`, `write_file`, `replace`, `grep_search`, `glob`,
  `web_fetch`, `google_web_search`, and single-underscore `mcp_<server>_<tool>`), shared
  `.agents/skills/<id>/SKILL.md` skills/pipelines, and `.gemini/settings.json` hooks (`SessionStart`,
  `BeforeTool`, `AfterTool`, `SessionEnd` with millisecond timeouts) are native. Pre/post-tool policy
  matchers are `native-hook` for `Bash`, `Edit`, `Write`, `NotebookEdit`, `apply_patch`, and
  `mcp__*` (translated to `mcp_*`); other tool matchers report `partial-hook` with prose fallback. A
  compatible `base` executable must be on `PATH`.
- **Antigravity:** direct workspace files avoid global plugin-name collisions: shared `AGENTS.md`,
  shared `.agents/skills/<id>/SKILL.md`, and `.agents/hooks.json` (`"base"` named-hook entry with
  camelCase JSON payloads: flat `SessionStart` injecting `systemMessage`, grouped `PreToolUse` /
  `PostToolUse` matching `run_command`, `write_file`, `write_to_file`, `create_file`, `edit_file`,
  `replace_file_content`, `multi_replace_file_content`, `call_mcp_tool`, and single-underscore
  `mcp_<server>_<tool>`). `PreToolUse` emits explicit `{"decision": "allow"}` or
  `{"decision": "deny", "reason": ...}` and `PostToolUse` observe policies emit `{}`. Canonical
  `session-end` remains `assisted` because Antigravity `Stop` fires per executor turn rather than
  guaranteed session end, and agent definitions remain `advisory` in `AGENTS.md` because standalone
  Antigravity workspace `agents/` directories outside plugins are not yet documented.
- **DSH:** runtime target. The integration reads `base canon export --json` and projects agents,
  skills, pipelines, and fidelity into the harness; the rendered fallback is the shared `AGENTS.md`
  plus `.agents/skills/`. Policies, MCP, and sandbox posture are not compiled — they stay prose so
  the adapter never claims a binding it cannot observe.

Base compiles canonical `match-tools` full-name globs to explicitly anchored regular expressions.
It never passes raw host regex through, avoiding Claude's unanchored-regex behavior diverging from
Codex or Copilot matching. Mutation capabilities are translated to each host's aliases: canonical
`Edit`/`Write`/`NotebookEdit` become Codex `apply_patch`, while canonical `apply_patch` becomes
Claude/Copilot `Edit`, Gemini `replace`, and Antigravity `edit_file`, `replace_file_content`, and
`multi_replace_file_content`; duplicates collapse deterministically. Gemini CLI translates
canonical `mcp__<server>__<tool>` globs to single-underscore `mcp_<server>_<tool>`, and
Antigravity adds `call_mcp_tool` alongside `mcp_<server>_<tool>` so wrapped MCP calls are
inspected at runtime. Copilot MCP server names are not a portable mechanical transform; only the
current built-in GitHub mapping is first-class.

Generated Copilot and Codex wrappers probe Base hook protocol 1. Built-in guards and canonical
`fail-closed: true` guards emit a target-native deny when Base is missing or incompatible;
context/observe and fail-open guards skip with no decision. The outer product may still fail open
on its own timeout. `base check` can prove the local binary probe, but not Codex trust state or a
remote Copilot cloud image.

The default-branch hook and `[security]` runtime policies recognize common `git`, `git.exe`,
explicit/forced refspecs, `HEAD`/`@` on the default branch, configured `deny-commands` (with
wrapper and short-flag normalization), `protected-paths` / `deny-read-paths` (with traversal and
symlink resolution), and configured MCP tool rules (`mcp__<server>__*`,
`<server>-mcp-server-*`, `mcp_<server>_*`, and Antigravity `call_mcp_tool`). On Cursor,
`beforeShellExecution` intercepts shell commands and shell file access, whereas non-shell file
tools and MCP calls rely on `.cursor/rules/base.mdc`. Shell aliases, wrappers, disabled hooks,
and host-specific escape paths remain possible. Server-side branch protection and access controls
are the authoritative boundary.

Generated Markdown and TOML carry a visible do-not-edit marker. JSON and copied binary skill
resources cannot carry comments; the generated manifest still owns and hash-protects them.
Allowlisted `.base/native/` Markdown and JSON inputs are composed before hashing so established
project configuration remains reproducible without hand-editing generated output. Manifest and
drift hashes canonicalize CRLF to LF for valid UTF-8 content, while non-UTF-8 resources are compared
byte-for-byte; Base therefore coexists with a project's chosen Git attributes instead of rewriting
them.

## Verified references

- [Claude Code skills](https://code.claude.com/docs/en/skills)
- [Claude Code subagents](https://code.claude.com/docs/en/sub-agents)
- [Claude Code hooks](https://code.claude.com/docs/en/hooks)
- [Codex Agent Skills](https://learn.chatgpt.com/docs/build-skills)
- [Codex subagents](https://learn.chatgpt.com/docs/agent-configuration/subagents)
- [Codex hooks](https://learn.chatgpt.com/docs/hooks)
- [GitHub Copilot Agent Skills](https://docs.github.com/en/copilot/how-tos/copilot-on-github/customize-copilot/customize-cloud-agent/add-skills)
- [GitHub Copilot custom-agent configuration](https://docs.github.com/en/copilot/reference/custom-agents-configuration)
- [GitHub Copilot hooks](https://docs.github.com/en/copilot/reference/hooks-reference)
- [VS Code prompt files](https://code.visualstudio.com/docs/agent-customization/prompt-files)
- [Cursor rules](https://docs.cursor.com/context/rules)
- [Cursor subagents, skills, and hooks](https://docs.cursor.com/agent/hooks)
- [Gemini CLI settings, context, agents, skills, and hooks](https://geminicli.com/docs/get-started/configuration/)
- [Antigravity customizations guide](https://antigravity.google/docs/features.md)
