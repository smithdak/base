# Harness pipeline surfaces

Compile repository skills to Claude Code (`.claude/skills/`), Cursor (`.cursor/skills/`), and the
open Agent Skills surface (`.agents/skills/`) shared by Codex, GitHub Copilot, Gemini CLI, and
Antigravity. Compile agents to each target's native project surface (`.claude/agents/`,
`.codex/agents/`, `.github/agents/`, `.cursor/agents/`, `.gemini/agents/`), with Antigravity
recording advisory role guidance in shared `AGENTS.md`. Pipelines use a Claude skill, a Cursor
skill, a shared Agent Skill, and a separate VS Code prompt-file profile for Copilot.

All six targets have repository lifecycle hooks for equivalent events. Codex project hooks require
explicit trust; Codex and Antigravity session-end policies remain assisted because `Stop` is
turn-scoped. Cursor hooks cover `sessionStart`, `beforeShellExecution`, `afterShellExecution`, and
`sessionEnd` via `.cursor/hooks.json`; non-shell tool gates retain prose fallback. Gemini CLI
uses `.gemini/settings.json` (`SessionStart`, `BeforeTool`, `AfterTool`, `SessionEnd`) and shares
`AGENTS.md` via `context.fileName`. Antigravity uses `.agents/hooks.json` (`SessionStart`,
`PreToolUse`, `PostToolUse`). Hook execution requires a `requires-base`-compatible binary in the
target environment.

Report fidelity, product profile, scope, and runtime/trust prerequisites per target. `native-hook`
means a documented lifecycle binding, not an authorization boundary; `hybrid-hook` means pending
approval is mechanical while denial routing remains behavioral; `partial-hook` means the native
binding does not cover the complete declared tool domain. Allowlisted target-specific migration
input lives under `.base/native/` and is composed into hash-owned output. Protect default branches
at the Git server. `[security]` rules in `.base/base.toml` compile into pre-tool hooks (`Read`,
`Write`, `Bash`, and MCP namespaces; shell-only on Cursor `beforeShellExecution`) plus Claude
`permissions.deny` and Codex `prefix_rule` defense-in-depth, and can be dry-run verified via
`base check --simulate`. Copilot sanitizes the current built-in GitHub MCP namespace to
`github-mcp-server-*`; Gemini CLI and Antigravity translate canonical `mcp__*` globs to
single-underscore `mcp_*` (and Antigravity also wires `call_mcp_tool`). Map verified namespaces
explicitly, and report arbitrary unmapped Copilot MCP matchers as `partial-hook` rather than guessing.
