//! Canonical Capability IR and declarative adapter profiles for Base v2.
//!
//! Maps portable capability primitives (`fs.read`, `fs.write`, `shell.exec`,
//! `git.push`, `mcp.call`, `net.fetch`, `web.search`) to each harness's native
//! tool names, rule-scoping surfaces, MCP config paths, and sandbox boundaries.

use serde::Serialize;

use crate::config::Target;

/// Portable tool/action capability independent of any single harness's tool naming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    FsRead,
    FsWrite,
    ShellExec,
    GitPush,
    McpCall,
    NetFetch,
    WebSearch,
    Unknown,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FsRead => "fs.read",
            Self::FsWrite => "fs.write",
            Self::ShellExec => "shell.exec",
            Self::GitPush => "git.push",
            Self::McpCall => "mcp.call",
            Self::NetFetch => "net.fetch",
            Self::WebSearch => "web.search",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleScopingSupport {
    NativePathScoped,
    AdvisoryInline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxSupport {
    NativeSettings,
    NativeConfigToml,
    AdvisoryOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpSurface {
    McpJson,
    CursorMcpJson,
    VsCodeMcpJson,
    GeminiSettings,
    CodexConfigToml,
    AdvisoryOnly,
}

#[derive(Debug, Clone, Copy)]
pub struct AdapterProfile {
    pub target: Target,
    pub root_instruction_file: &'static str,
    pub rule_scoping: RuleScopingSupport,
    pub sandbox_support: SandboxSupport,
    pub mcp_surface: McpSurface,
    pub shell_tools: &'static [&'static str],
    pub write_tools: &'static [&'static str],
    pub read_tools: &'static [&'static str],
    pub hook_protocol_event_post_tool: Option<&'static str>,
}

pub const fn adapter_profile(target: Target) -> AdapterProfile {
    match target {
        Target::Claude => AdapterProfile {
            target,
            root_instruction_file: "CLAUDE.md",
            rule_scoping: RuleScopingSupport::NativePathScoped,
            sandbox_support: SandboxSupport::NativeSettings,
            mcp_surface: McpSurface::McpJson,
            shell_tools: &["Bash"],
            write_tools: &["Edit", "MultiEdit", "Write", "NotebookEdit", "apply_patch"],
            read_tools: &["Read", "Grep", "Glob"],
            hook_protocol_event_post_tool: Some("PostToolUse"),
        },
        Target::Codex => AdapterProfile {
            target,
            root_instruction_file: "AGENTS.md",
            rule_scoping: RuleScopingSupport::AdvisoryInline,
            sandbox_support: SandboxSupport::NativeConfigToml,
            mcp_surface: McpSurface::CodexConfigToml,
            shell_tools: &["Bash"],
            write_tools: &["apply_patch"],
            read_tools: &["Read", "Grep", "Glob"],
            hook_protocol_event_post_tool: Some("PostToolUse"),
        },
        Target::Copilot => AdapterProfile {
            target,
            root_instruction_file: ".github/copilot-instructions.md",
            rule_scoping: RuleScopingSupport::NativePathScoped,
            sandbox_support: SandboxSupport::AdvisoryOnly,
            mcp_surface: McpSurface::VsCodeMcpJson,
            shell_tools: &["Bash"],
            write_tools: &["Edit", "Write", "NotebookEdit"],
            read_tools: &["Read", "Grep", "Glob"],
            hook_protocol_event_post_tool: Some("PostToolUse"),
        },
        Target::Cursor => AdapterProfile {
            target,
            root_instruction_file: ".cursor/rules/base.mdc",
            rule_scoping: RuleScopingSupport::NativePathScoped,
            sandbox_support: SandboxSupport::AdvisoryOnly,
            mcp_surface: McpSurface::CursorMcpJson,
            shell_tools: &["Bash"],
            write_tools: &["Edit", "Write"],
            read_tools: &["Read", "Grep", "Glob"],
            hook_protocol_event_post_tool: Some("afterShellExecution"),
        },
        Target::Gemini => AdapterProfile {
            target,
            root_instruction_file: "AGENTS.md",
            rule_scoping: RuleScopingSupport::AdvisoryInline,
            sandbox_support: SandboxSupport::AdvisoryOnly,
            mcp_surface: McpSurface::GeminiSettings,
            shell_tools: &["run_shell_command"],
            write_tools: &["write_file", "replace"],
            read_tools: &["read_file", "grep_search", "glob"],
            hook_protocol_event_post_tool: Some("AfterTool"),
        },
        Target::Antigravity => AdapterProfile {
            target,
            root_instruction_file: "AGENTS.md",
            rule_scoping: RuleScopingSupport::AdvisoryInline,
            sandbox_support: SandboxSupport::AdvisoryOnly,
            mcp_surface: McpSurface::AdvisoryOnly,
            shell_tools: &["run_command"],
            write_tools: &[
                "write_file",
                "write_to_file",
                "create_file",
                "edit_file",
                "replace_file_content",
                "multi_replace_file_content",
            ],
            read_tools: &[
                "read_file",
                "view_file",
                "view_file_outline",
                "view_code_item",
                "grep_search",
                "find_by_name",
                "list_dir",
            ],
            hook_protocol_event_post_tool: Some("PostToolUse"),
        },
        Target::Dsh => AdapterProfile {
            target,
            // Runtime adapter: the DSH plugin reads canon through `base canon export`. The rendered
            // fallback shares the AGENTS.md family, so agents and skills stay advisory there.
            root_instruction_file: "AGENTS.md",
            rule_scoping: RuleScopingSupport::AdvisoryInline,
            sandbox_support: SandboxSupport::AdvisoryOnly,
            mcp_surface: McpSurface::AdvisoryOnly,
            shell_tools: &["pwsh", "bash", "wsl"],
            write_tools: &["write", "edit"],
            read_tools: &["read", "grep", "glob"],
            hook_protocol_event_post_tool: None,
        },
    }
}
pub fn classify_tool(tool_name: &str) -> Capability {
    let trimmed = tool_name.trim();
    if trimmed.is_empty() {
        return Capability::Unknown;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "call_mcp_tool"
        || lower.starts_with("mcp__")
        || lower.starts_with("mcp_")
        || lower.contains("-mcp-server-")
        || lower.starts_with("plugin_")
    {
        return Capability::McpCall;
    }
    match lower.as_str() {
        "bash" | "pwsh" | "powershell" | "wsl" | "shell" | "run_command" | "run_shell_command"
        | "terminal" => Capability::ShellExec,
        "edit"
        | "multiedit"
        | "write"
        | "notebookedit"
        | "apply_patch"
        | "replace"
        | "write_file"
        | "write_to_file"
        | "create_file"
        | "edit_file"
        | "replace_file_content"
        | "multi_replace_file_content" => Capability::FsWrite,
        "read" | "grep" | "glob" | "read_file" | "view_file" | "view_file_outline"
        | "view_code_item" | "grep_search" | "find_by_name" | "list_dir" => Capability::FsRead,
        "webfetch" | "web_fetch" | "fetch_url" => Capability::NetFetch,
        "websearch" | "google_web_search" | "search_web" => Capability::WebSearch,
        _ => Capability::Unknown,
    }
}

/// Deterministic token estimate (`ceil(chars / 4)`) for context-budget auditing.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

pub fn scoped_rule_path(rule_id: &str, target: Target) -> String {
    match target {
        Target::Claude => format!(".claude/rules/{rule_id}.md"),
        Target::Cursor => format!(".cursor/rules/{rule_id}.mdc"),
        Target::Copilot => format!(".github/instructions/{rule_id}.instructions.md"),
        Target::Codex | Target::Gemini | Target::Antigravity | Target::Dsh => {
            "AGENTS.md".to_owned()
        }
    }
}

pub fn mcp_output_path(target: Target) -> Option<&'static str> {
    match adapter_profile(target).mcp_surface {
        McpSurface::McpJson => Some(".mcp.json"),
        McpSurface::CursorMcpJson => Some(".cursor/mcp.json"),
        McpSurface::VsCodeMcpJson => Some(".vscode/mcp.json"),
        McpSurface::GeminiSettings => Some(".gemini/settings.json"),
        McpSurface::CodexConfigToml => Some(".codex/config.toml"),
        McpSurface::AdvisoryOnly => None,
    }
}

pub fn sandbox_fidelity(target: Target) -> (&'static str, &'static str) {
    match adapter_profile(target).sandbox_support {
        SandboxSupport::NativeSettings => ("native", ".claude/settings.json"),
        SandboxSupport::NativeConfigToml => ("native", ".codex/config.toml"),
        SandboxSupport::AdvisoryOnly => ("advisory", adapter_profile(target).root_instruction_file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_tools_across_all_harnesses() {
        assert_eq!(classify_tool("Bash"), Capability::ShellExec);
        assert_eq!(classify_tool("pwsh"), Capability::ShellExec);
        assert_eq!(classify_tool("run_command"), Capability::ShellExec);
        assert_eq!(classify_tool("run_shell_command"), Capability::ShellExec);

        assert_eq!(classify_tool("Edit"), Capability::FsWrite);
        assert_eq!(classify_tool("apply_patch"), Capability::FsWrite);
        assert_eq!(classify_tool("replace"), Capability::FsWrite);
        assert_eq!(classify_tool("replace_file_content"), Capability::FsWrite);

        assert_eq!(classify_tool("Read"), Capability::FsRead);
        assert_eq!(classify_tool("grep_search"), Capability::FsRead);
        assert_eq!(classify_tool("view_file"), Capability::FsRead);

        assert_eq!(
            classify_tool("mcp__github__push_files"),
            Capability::McpCall
        );
        assert_eq!(classify_tool("mcp_github_push_files"), Capability::McpCall);
        assert_eq!(classify_tool("call_mcp_tool"), Capability::McpCall);
        assert_eq!(
            classify_tool("github-mcp-server-push_files"),
            Capability::McpCall
        );
    }

    #[test]
    fn token_estimation_is_deterministic() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
    }

    #[test]
    fn classifies_network_tools() {
        for tool in ["webfetch", "web_fetch", "fetch_url", "WebFetch"] {
            assert_eq!(classify_tool(tool), Capability::NetFetch, "tool {tool}");
        }
        for tool in ["websearch", "google_web_search", "search_web", "WebSearch"] {
            assert_eq!(classify_tool(tool), Capability::WebSearch, "tool {tool}");
        }
    }

    #[test]
    fn mcp_surface_paths_match_profiles() {
        assert_eq!(mcp_output_path(Target::Claude), Some(".mcp.json"));
        assert_eq!(mcp_output_path(Target::Codex), Some(".codex/config.toml"));
        assert_eq!(mcp_output_path(Target::Copilot), Some(".vscode/mcp.json"));
        assert_eq!(mcp_output_path(Target::Cursor), Some(".cursor/mcp.json"));
        assert_eq!(
            mcp_output_path(Target::Gemini),
            Some(".gemini/settings.json")
        );
        assert_eq!(mcp_output_path(Target::Antigravity), None);
        assert_eq!(mcp_output_path(Target::Dsh), None);
    }

    #[test]
    fn sandbox_fidelity_matches_profiles() {
        assert_eq!(
            sandbox_fidelity(Target::Claude),
            ("native", ".claude/settings.json")
        );
        assert_eq!(
            sandbox_fidelity(Target::Codex),
            ("native", ".codex/config.toml")
        );
        assert_eq!(
            sandbox_fidelity(Target::Copilot),
            ("advisory", ".github/copilot-instructions.md")
        );
        assert_eq!(
            sandbox_fidelity(Target::Cursor),
            ("advisory", ".cursor/rules/base.mdc")
        );
        assert_eq!(sandbox_fidelity(Target::Gemini), ("advisory", "AGENTS.md"));
        assert_eq!(
            sandbox_fidelity(Target::Antigravity),
            ("advisory", "AGENTS.md")
        );
        assert_eq!(sandbox_fidelity(Target::Dsh), ("advisory", "AGENTS.md"));
    }
}
