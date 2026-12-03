use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use command_group::CommandGroup;
use serde::Serialize;
use serde_json::{Value, json};

use crate::canon::{Policy, PolicyMode};
use crate::cli::{HookArgs, HookCommand};
use crate::config::{Config, GateKind, McpAccessMode, SecurityPolicy, Target};
use crate::find_project_root;
use crate::integrity::{glob_match, normalize_repo_path_from_cwd, tool_glob_match};
use crate::process::{wait_group_timeout, wait_until};

use super::load_project;

const MAX_POLICY_OUTPUT: usize = 64 * 1024;
const MAX_HOOK_INPUT: u64 = 8 * 1024 * 1024;

pub fn run(args: HookArgs) -> Result<()> {
    match args.command {
        HookCommand::Capabilities {
            require,
            require_features,
        } => {
            let version = semver::Version::parse(env!("CARGO_PKG_VERSION"))
                .expect("Cargo package version is semantic");
            if let Some(requirement) = require {
                let requirement = semver::VersionReq::parse(&requirement)
                    .context("invalid required Base semantic-version range")?;
                if !requirement.matches(&version) {
                    bail!("Base {version} does not satisfy required range `{requirement}`");
                }
            }
            let features = ["pre-tool", "policy", "observe", "trust-v2"];
            for feature in require_features {
                if !features.contains(&feature.as_str()) {
                    bail!("Base hook protocol 2 does not support required feature `{feature}`");
                }
            }
            println!(
                "{}",
                json!({
                    "protocol": 2,
                    "version": version.to_string(),
                    "features": features
                })
            );
            Ok(())
        }
        HookCommand::PreTool {
            target,
            default_branch,
        } => pre_tool(target, &default_branch),
        HookCommand::Policy { id, target } => {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_policy(&id, target)))
            {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => {
                    emit_denial(
                        target,
                        &format!("base policy `{id}` failed cleanly (fail-closed): {error:#}"),
                    );
                    Ok(())
                }
                Err(_) => {
                    emit_denial(
                        target,
                        &format!("base policy `{id}` panicked (fail-closed)"),
                    );
                    Ok(())
                }
            }
        }
        HookCommand::Observe { target } => {
            // Flight recorder is strictly fail-open so post-tool telemetry never disrupts work.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_observe(target)));
            if target == Target::Antigravity {
                println!("{{}}");
            }
            Ok(())
        }
        HookCommand::ClaudePreTool { default_branch } => pre_tool(Target::Claude, &default_branch),
    }
}

fn run_observe(target: Target) -> Result<()> {
    let mut raw = String::new();
    io::stdin()
        .take(MAX_HOOK_INPUT)
        .read_to_string(&mut raw)
        .ok();
    if raw.trim().is_empty() {
        return Ok(());
    }
    let event: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return Ok(()),
    };
    let cwd = std::env::current_dir().ok();
    let effective_cwd = tool_effective_cwd(&event, cwd.as_deref());
    let project_root = effective_cwd
        .as_deref()
        .or(cwd.as_deref())
        .and_then(|dir| find_project_root(dir).ok());
    let Some(project_root) = project_root else {
        return Ok(());
    };
    let session_env = std::env::var("BASE_SESSION")
        .ok()
        .filter(|v| !v.trim().is_empty());
    let Some((work_item, run_slug)) =
        super::state::active_run_for_session(&project_root, session_env.as_deref())
    else {
        return Ok(());
    };

    let (tool_name, input) = extract_tool_call(&event);
    if tool_name.trim().is_empty() {
        return Ok(());
    }
    let capability = crate::capability::classify_tool(&tool_name);
    let mut raw_paths = Vec::new();
    collect_input_paths(input, None, false, &mut raw_paths);
    let mut paths = Vec::new();
    for raw_path in raw_paths {
        if let Some(norm) = normalize_repo_path_from_cwd(
            raw_path,
            Some(&project_root),
            effective_cwd.as_deref().or(Some(&project_root)),
        ) && !paths.contains(&norm)
        {
            paths.push(norm);
        }
    }

    let run_rel = format!(".base/runs/{run_slug}");
    if !matches!(
        crate::integrity::probe_relative_path(&project_root, &run_rel)?,
        crate::integrity::RelativePathState::RegularDir
    ) {
        return Ok(());
    }
    let log_rel = format!("{run_rel}/session.jsonl");
    if matches!(
        crate::integrity::probe_relative_path(&project_root, &log_rel)?,
        crate::integrity::RelativePathState::LinkOrReparse(_)
    ) {
        return Ok(());
    }
    let entry = json!({
        "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "target": target.to_string(),
        "session": session_env,
        "work_item": work_item,
        "capability": capability.as_str(),
        "tool": tool_name,
        "paths": paths,
    });
    let mut line = serde_json::to_string(&entry)?;
    line.push('\n');
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(project_root.join(&log_rel))?;
    file.write_all(line.as_bytes())?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PreToolEvaluation {
    pub allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub fn evaluate_pre_tool(
    event: &Value,
    config: Option<&Config>,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
    default_branch: &str,
    current_branch: Option<&str>,
) -> PreToolEvaluation {
    let loaded_config;
    let effective_config = match config {
        Some(cfg) => Some(cfg),
        None => {
            loaded_config = project_root.and_then(|root| Config::load(root).ok());
            loaded_config.as_ref()
        }
    };
    let effective_cwd = tool_effective_cwd(event, cwd.or(project_root));
    let (raw_tool, input) = extract_tool_call(event);

    if let Some(reason) = effective_config.and_then(|cfg| {
        approval_artifact_write_reason_with_config(
            event,
            cfg,
            project_root,
            effective_cwd.as_deref(),
        )
    }) {
        return PreToolEvaluation {
            allowed: false,
            rule: Some("stage-approval-artifact".to_owned()),
            reason: Some(reason),
        };
    }

    if effective_config.is_some()
        && let Some(reason) =
            control_plane_write_reason(event, project_root, effective_cwd.as_deref())
    {
        return PreToolEvaluation {
            allowed: false,
            rule: Some("base-policy-protection".to_owned()),
            reason: Some(reason),
        };
    }

    if let Some(security) = effective_config
        .map(|cfg| &cfg.security)
        .filter(|sec| !sec.is_empty())
        && let Some((rule, reason)) =
            security_denial_reason(event, security, project_root, effective_cwd.as_deref())
    {
        return PreToolEvaluation {
            allowed: false,
            rule: Some(rule),
            reason: Some(reason),
        };
    }

    if let Some((rule, reason)) = denial_reason_with_rule(event, default_branch, current_branch) {
        return PreToolEvaluation {
            allowed: false,
            rule: Some(rule.to_owned()),
            reason: Some(reason),
        };
    }

    if is_mutating_or_unknown_tool(&raw_tool, input, event)
        && let Some(reason) = project_root.and_then(pending_gate_reason)
    {
        return PreToolEvaluation {
            allowed: false,
            rule: Some("stage-approval-pending".to_owned()),
            reason: Some(reason),
        };
    }

    PreToolEvaluation {
        allowed: true,
        rule: None,
        reason: None,
    }
}

fn find_base_config_root(start: &Path) -> Option<PathBuf> {
    let start = start.canonicalize().ok()?;
    for directory in start.ancestors() {
        if directory.join(".base/base.toml").is_file() {
            return Some(directory.to_path_buf());
        }
    }
    for directory in start.ancestors() {
        if directory.join(".base").is_dir() {
            return Some(directory.to_path_buf());
        }
    }
    None
}

fn pre_tool(target: Target, default_branch: &str) -> Result<()> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pre_tool_inner(target, default_branch)
    })) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => {
            emit_denial(
                target,
                &format!("base guardrail error: {error:#}; guarded tool calls remain denied"),
            );
            Ok(())
        }
        Err(_) => {
            emit_denial(
                target,
                "base guardrail internal failure; guarded tool calls remain denied",
            );
            Ok(())
        }
    }
}

fn pre_tool_inner(target: Target, default_branch: &str) -> Result<()> {
    let input = read_input()?;
    let event: Value = serde_json::from_str(&input).context("invalid pre-tool hook JSON")?;
    let cwd = event_cwd(&event).or_else(|| std::env::current_dir().ok());
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = &cwd {
        candidates.push(dir.clone());
    }
    for env_key in ["CLAUDE_PROJECT_DIR", "BASE_PROJECT_ROOT"] {
        if let Some(val) = std::env::var_os(env_key)
            && !val.is_empty()
        {
            candidates.push(PathBuf::from(val));
        }
    }
    if let Ok(proc_cwd) = std::env::current_dir()
        && !candidates.contains(&proc_cwd)
    {
        candidates.push(proc_cwd);
    }

    let project_root = candidates
        .iter()
        .find_map(|dir| find_base_config_root(dir))
        .or_else(|| {
            candidates
                .iter()
                .find_map(|dir| find_project_root(dir).ok())
        });

    let config = if let Some(root) = project_root.as_deref() {
        let config_path = Config::path(root);
        if fs::symlink_metadata(&config_path).is_ok() {
            match Config::load(root) {
                Ok(cfg) => Some(cfg),
                Err(error) => {
                    emit_denial(
                        target,
                        &format!(
                            "base security policy: invalid `.base/base.toml` ({error:#}); guarded tool calls remain denied"
                        ),
                    );
                    return Ok(());
                }
            }
        } else if root.join(".base").is_dir() {
            emit_denial(
                target,
                "base security policy: `.base/base.toml` is missing inside a Base repository; guarded tool calls remain denied",
            );
            return Ok(());
        } else {
            None
        }
    } else {
        None
    };
    let current_branch = project_root.as_deref().and_then(current_branch);
    let eval = evaluate_pre_tool(
        &event,
        config.as_ref(),
        project_root.as_deref(),
        cwd.as_deref(),
        default_branch,
        current_branch.as_deref(),
    );
    if let Some(reason) = eval.reason {
        emit_denial(target, &reason);
    } else {
        emit_allow(target);
    }
    Ok(())
}

fn run_policy(id: &str, target: Target) -> Result<()> {
    let input = read_input()?;
    let event: Value = serde_json::from_str(&input).context("invalid lifecycle hook JSON")?;
    let start = event_cwd(&event)
        .or_else(|| std::env::current_dir().ok())
        .context("hook event has no usable working directory")?;
    let project_root = find_project_root(&start)?;
    let (_, canon) = load_project(&project_root)?;
    let policy = canon
        .policies
        .get(id)
        .with_context(|| format!("unknown policy `{id}`"))?;
    if !policy.source.repo_resident() {
        bail!("policy `{id}` is global-only and cannot back a repository hook");
    }

    let result = execute_policy(policy, &project_root, input.as_bytes());
    let output = match result {
        Ok(output) if output.timed_out => {
            return policy_failure(
                policy,
                target,
                format!(
                    "policy `{id}` timed out after {} seconds",
                    policy.meta.timeout_seconds
                ),
            );
        }
        Ok(output) if !output.status.success() => {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let suffix = if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            };
            return policy_failure(
                policy,
                target,
                format!("policy `{id}` exited {}{suffix}", output.status),
            );
        }
        Ok(output) => output,
        Err(error) => {
            return policy_failure(policy, target, format!("policy `{id}` failed: {error:#}"));
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    match policy.meta.mode {
        PolicyMode::Context => {
            if !stdout.is_empty() {
                emit_context(target, policy, &stdout);
            } else if target == Target::Antigravity
                && policy.meta.event == crate::canon::PolicyEvent::PostToolUse
            {
                println!("{{}}");
            }
        }
        PolicyMode::Observe => {
            if target == Target::Antigravity {
                match policy.meta.event {
                    crate::canon::PolicyEvent::PreToolUse => emit_allow(target),
                    crate::canon::PolicyEvent::PostToolUse => println!("{{}}"),
                    _ => {}
                }
            }
        }
        PolicyMode::Guard => {
            let decision: Value = match serde_json::from_str(&stdout) {
                Ok(decision) => decision,
                Err(error) => {
                    return policy_failure(
                        policy,
                        target,
                        format!("guard policy `{id}` must emit one JSON decision object: {error}"),
                    );
                }
            };
            match decision.get("decision").and_then(Value::as_str) {
                // Absence of an explicit decision is safer than granting around
                // another runtime permission or policy layer.
                Some("allow") => emit_allow(target),
                Some("deny") => {
                    let reason = decision
                        .get("reason")
                        .and_then(Value::as_str)
                        .filter(|reason| !reason.trim().is_empty())
                        .unwrap_or("denied by canonical Base policy");
                    emit_denial(target, reason);
                }
                value => {
                    return policy_failure(
                        policy,
                        target,
                        format!(
                            "guard policy `{id}` emitted unsupported decision `{}`",
                            value.unwrap_or("missing")
                        ),
                    );
                }
            }
        }
    }
    Ok(())
}

fn policy_failure(policy: &Policy, target: Target, reason: String) -> Result<()> {
    if policy.meta.mode == PolicyMode::Guard && policy.meta.fail_closed {
        emit_denial(target, &reason);
    } else {
        eprintln!("base hook warning: {reason}");
        if target == Target::Antigravity {
            match policy.meta.event {
                crate::canon::PolicyEvent::PreToolUse => emit_allow(target),
                crate::canon::PolicyEvent::PostToolUse => println!("{{}}"),
                _ => {}
            }
        }
    }
    Ok(())
}

struct PolicyOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    timed_out: bool,
}

fn execute_policy(policy: &Policy, project_root: &Path, input: &[u8]) -> Result<PolicyOutput> {
    let (program, args) = policy
        .meta
        .command
        .split_first()
        .expect("canon validation requires policy argv");
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(project_root)
        .env_remove("BASE_SIGNING_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .group_spawn()
        .with_context(|| format!("cannot start policy command `{program}`"))?;

    let mut stdin = child
        .inner()
        .stdin
        .take()
        .context("policy stdin unavailable")?;
    let input = input.to_vec();
    let stdin_writer = thread::spawn(move || {
        let result = stdin.write_all(&input);
        drop(stdin);
        result
    });

    let stdout = child
        .inner()
        .stdout
        .take()
        .context("policy stdout unavailable")?;
    let stderr = child
        .inner()
        .stderr
        .take()
        .context("policy stderr unavailable")?;
    let stdout_reader = thread::spawn(move || read_capped(stdout, MAX_POLICY_OUTPUT));
    let stderr_reader = thread::spawn(move || read_capped(stderr, MAX_POLICY_OUTPUT));

    let timeout = Duration::from_secs(policy.meta.timeout_seconds);
    let waited = wait_group_timeout(&mut child, timeout, || {
        stdin_writer.is_finished() && stdout_reader.is_finished() && stderr_reader.is_finished()
    });
    let status = match waited {
        Ok(Some(status)) => (status, false),
        Ok(None) => {
            let _ = child.kill();
            let status = child.wait().context("cannot reap timed-out policy")?;
            wait_until(Duration::from_secs(1), || {
                stdin_writer.is_finished()
                    && stdout_reader.is_finished()
                    && stderr_reader.is_finished()
            });
            (status, true)
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            wait_until(Duration::from_secs(1), || {
                stdin_writer.is_finished()
                    && stdout_reader.is_finished()
                    && stderr_reader.is_finished()
            });
            return Err(error).context("cannot wait for policy");
        }
    };
    let stdout = join_policy_reader(stdout_reader, "stdout")?;
    let stderr = join_policy_reader(stderr_reader, "stderr")?;
    // A child that exits without consuming stdin may close the pipe early; the
    // process status and policy protocol remain authoritative. Joining here is
    // essential so a timed-out non-reader cannot leave the writer behind.
    if stdin_writer.is_finished() {
        let _ = stdin_writer
            .join()
            .map_err(|_| anyhow::anyhow!("policy stdin writer panicked"))?;
    }
    Ok(PolicyOutput {
        status: status.0,
        stdout,
        stderr,
        timed_out: status.1,
    })
}

fn join_policy_reader(
    reader: thread::JoinHandle<io::Result<Vec<u8>>>,
    stream: &str,
) -> Result<Vec<u8>> {
    if !reader.is_finished() {
        // Cleanup has already exceeded its bounded grace period. Detach the
        // reader rather than turning a policy timeout into an unbounded hang.
        return Ok(Vec::new());
    }
    reader
        .join()
        .map_err(|_| anyhow::anyhow!("policy {stream} reader panicked"))?
        .with_context(|| format!("cannot read policy {stream}"))
}

fn read_capped(mut reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut retained = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(retained.len());
        retained.extend_from_slice(&buffer[..read.min(remaining)]);
    }
    Ok(retained)
}

fn read_input() -> Result<String> {
    let mut input = String::new();
    io::stdin()
        .take(MAX_HOOK_INPUT + 1)
        .read_to_string(&mut input)?;
    if input.len() as u64 > MAX_HOOK_INPUT {
        bail!(
            "hook input exceeds the {} byte safety limit",
            MAX_HOOK_INPUT
        );
    }
    Ok(input)
}

fn event_cwd(event: &Value) -> Option<PathBuf> {
    event
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|cwd| !cwd.trim().is_empty())
        .or_else(|| {
            event
                .pointer("/workspacePaths/0")
                .and_then(Value::as_str)
                .filter(|cwd| !cwd.trim().is_empty())
        })
        .map(PathBuf::from)
}

fn tool_effective_cwd(event: &Value, base_cwd: Option<&Path>) -> Option<PathBuf> {
    let (_, input) = extract_tool_call(event);
    let sub = input
        .get("directory")
        .or_else(|| input.get("workdir"))
        .or_else(|| input.get("dir_path"))
        .or_else(|| input.get("cwd"))
        .or_else(|| input.get("Cwd"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match sub {
        Some(raw) => {
            let p = Path::new(raw);
            if p.is_absolute() {
                Some(p.to_path_buf())
            } else if let Some(base) = base_cwd {
                Some(base.join(p))
            } else {
                Some(p.to_path_buf())
            }
        }
        None => base_cwd.map(Path::to_path_buf),
    }
}

fn is_mutating_or_unknown_tool(raw_tool: &str, input: &Value, event: &Value) -> bool {
    let tool = raw_tool.to_ascii_lowercase();
    if matches!(
        tool.as_str(),
        "read"
            | "read_file"
            | "grep"
            | "grep_search"
            | "glob"
            | "find_by_name"
            | "list_dir"
            | "ls"
            | "websearch"
            | "web_search"
            | "webfetch"
            | "web_fetch"
            | "read_url_content"
    ) {
        return false;
    }
    let empty_map = std::collections::BTreeMap::new();
    if let Some((_, mcp_tool)) = parse_mcp_server_and_tool(raw_tool, &empty_map) {
        return !is_read_only_mcp_tool(&mcp_tool);
    }
    if is_shell_tool(&tool) {
        let cmd = extract_command(input, event);
        // Shell tools remain denied while a gate is pending unless explicitly empty.
        return !cmd.trim().is_empty() || tool.is_empty();
    }
    true
}

const CONTROL_PLANE_PROTECTED_PATHS: [&str; 27] = [
    ".base",
    ".base/base.toml",
    ".base/base.lock",
    ".base/packs",
    ".base/packs/**",
    ".base/native",
    ".base/native/**",
    ".claude",
    ".claude/settings.json",
    ".codex",
    ".codex/hooks.json",
    ".codex/config.toml",
    ".codex/rules",
    ".codex/rules/base.rules",
    ".github",
    ".github/hooks",
    ".github/hooks/base.json",
    ".cursor",
    ".cursor/hooks.json",
    ".cursor/mcp.json",
    ".gemini",
    ".gemini/settings.json",
    ".agents",
    ".agents/hooks.json",
    ".mcp.json",
    ".vscode/mcp.json",
    ".base/state",
];

fn control_plane_write_reason(
    event: &Value,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<String> {
    let synthetic = SecurityPolicy {
        protected_paths: CONTROL_PLANE_PROTECTED_PATHS
            .iter()
            .map(|p| (*p).to_owned())
            .collect(),
        ..SecurityPolicy::default()
    };
    let (tool_name, input) = extract_tool_call(event);
    let (_, reason) =
        security_path_reason(&tool_name, input, event, &synthetic, project_root, cwd)?;
    Some(reason.replace("security.protected-paths", "base control-plane protection"))
}

fn emit_denial(target: Target, reason: &str) {
    let output = match target {
        Target::Claude | Target::Codex => json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason
            }
        }),
        Target::Copilot => json!({
            "permissionDecision": "deny",
            "permissionDecisionReason": reason
        }),
        Target::Cursor => json!({
            "permission": "deny",
            "user_message": reason,
            "agent_message": reason
        }),
        Target::Gemini | Target::Antigravity | Target::Dsh => json!({
            "decision": "deny",
            "reason": reason
        }),
    };
    println!("{output}");
}

fn emit_allow(target: Target) {
    if matches!(target, Target::Gemini | Target::Antigravity) {
        println!("{}", json!({ "decision": "allow" }));
    }
}

fn policy_hook_event_name(policy: &Policy, target: Target) -> &'static str {
    match target {
        Target::Gemini => match policy.meta.event {
            crate::canon::PolicyEvent::SessionStart => "SessionStart",
            crate::canon::PolicyEvent::PreToolUse => "BeforeTool",
            crate::canon::PolicyEvent::PostToolUse => "AfterTool",
            crate::canon::PolicyEvent::SessionEnd => "SessionEnd",
        },
        _ => policy.meta.event.claude_name(),
    }
}

fn emit_context(target: Target, policy: &Policy, context: &str) {
    let event = policy_hook_event_name(policy, target);
    let output = match target {
        Target::Claude | Target::Codex | Target::Gemini => json!({
            "hookSpecificOutput": {
                "hookEventName": event,
                "additionalContext": context
            }
        }),
        Target::Copilot => json!({ "additionalContext": context }),
        Target::Cursor => json!({ "additional_context": context }),
        Target::Antigravity => json!({
            "injectSteps": [{
                "systemMessage": {
                    "systemMessage": context
                }
            }]
        }),
        Target::Dsh => json!({ "additionalContext": context }),
    };
    println!("{output}");
}

/// A request is pending until an explicit, request-bound approval exists.
/// Denial terminates the planned path and keeps mutating tools blocked.
/// Malformed, unbound, or unreadable artifacts remain fail-closed.
fn pending_gate_reason(project_root: &Path) -> Option<String> {
    let runs = project_root.join(".base/runs");
    match crate::integrity::probe_relative_path(project_root, ".base/runs") {
        Ok(crate::integrity::RelativePathState::RegularDir) => {}
        Ok(crate::integrity::RelativePathState::Missing) => return None,
        Ok(crate::integrity::RelativePathState::LinkOrReparse(at)) => {
            return Some(format!(
                "base stage gate: `.base/runs` traverses a symlink or reparse point (`{at}`); mutating tools remain denied"
            ));
        }
        Ok(
            crate::integrity::RelativePathState::RegularFile
            | crate::integrity::RelativePathState::Other,
        ) => {
            return Some(
                "base stage gate: `.base/runs` is not a regular directory; mutating tools remain denied"
                    .to_owned(),
            );
        }
        Err(error) => {
            return Some(format!(
                "base stage gate: cannot inspect `.base/runs` ({error}); mutating tools remain denied"
            ));
        }
    }
    let config = match Config::load(project_root) {
        Ok(cfg) => cfg,
        Err(error) => {
            return Some(format!(
                "base stage gate: `.base/base.toml` is invalid ({error:#}); mutating tools remain denied"
            ));
        }
    };
    let request_paths: Vec<(String, String)> = config
        .gates
        .iter()
        .filter(|gate| gate.kind == GateKind::StageApproval && gate.satisfied_by.is_some())
        .map(|gate| (gate.id.clone(), gate.request_path()))
        .collect();
    if request_paths.is_empty() {
        return None;
    }
    let read_entries = match fs::read_dir(&runs) {
        Ok(entries) => entries,
        Err(error) => {
            return Some(format!(
                "base stage gate: cannot scan `.base/runs` ({error}); mutating tools remain denied"
            ));
        }
    };
    let mut run_directories = Vec::new();
    for entry in read_entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::integrity::is_link_or_reparse_point(&meta) {
            return Some(format!(
                "base stage gate: run folder `{}` traverses a symlink or reparse point; mutating tools remain denied",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("<run>")
            ));
        }
        if meta.is_dir() {
            run_directories.push(path);
        }
    }
    run_directories.sort();
    for run in run_directories {
        let Some(run_slug) = run.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        for (gate_id, request_path) in &request_paths {
            let req_project_rel = format!(".base/runs/{run_slug}/{request_path}");
            let path = run.join(request_path.replace('/', std::path::MAIN_SEPARATOR_STR));
            if fs::symlink_metadata(&path).is_err() {
                continue;
            }
            let Some(req_bytes) =
                crate::integrity::read_safe_relative_file(project_root, &req_project_rel)
                    .ok()
                    .flatten()
            else {
                return Some(format!(
                    "base stage gate: {run_slug} {gate_id} has an unsafe or unreadable request file; mutating tools remain denied"
                ));
            };
            let req_sha = crate::integrity::digest(&req_bytes);
            let response_rel = request_path
                .strip_suffix(".request")
                .expect("request paths always have a request suffix");
            let response_project_rel = format!(".base/runs/{run_slug}/{response_rel}");
            let response = run.join(response_rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            let pending = path
                .strip_prefix(project_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let run_and_gate = run_and_gate(&runs, &path, gate_id);
            if fs::symlink_metadata(&response).is_ok() {
                let Some(resp_bytes) =
                    crate::integrity::read_safe_relative_file(project_root, &response_project_rel)
                        .ok()
                        .flatten()
                else {
                    return Some(format!(
                        "base stage gate: {run_and_gate} verdict traverses a symlink or is unreadable; mutating tools remain denied"
                    ));
                };
                let source = String::from_utf8_lossy(&resp_bytes);
                let mut has_header = false;
                let mut gate_val: Option<String> = None;
                let mut run_val: Option<String> = None;
                let mut verdict: Option<String> = None;
                let mut by_val: Option<String> = None;
                let mut at_val: Option<String> = None;
                let mut bound_req_sha: Option<String> = None;
                let mut non_canonical = false;
                for line in source.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if trimmed == "# Gate decision: approved"
                        || trimmed == "# Gate decision: denied"
                    {
                        has_header = true;
                    } else if let Some(v) = trimmed.strip_prefix("- gate:") {
                        if gate_val.is_some() {
                            non_canonical = true;
                        }
                        gate_val = Some(v.trim().to_owned());
                    } else if let Some(v) = trimmed.strip_prefix("- run:") {
                        if run_val.is_some() {
                            non_canonical = true;
                        }
                        run_val = Some(v.trim().to_owned());
                    } else if let Some(v) = trimmed.strip_prefix("- verdict:") {
                        if verdict.is_some() {
                            return Some(format!(
                                "base stage gate: {run_and_gate} has duplicate verdict lines; mutating tools remain denied"
                            ));
                        }
                        verdict = Some(v.trim().to_owned());
                    } else if let Some(v) = trimmed.strip_prefix("- by:") {
                        if by_val.is_some() {
                            non_canonical = true;
                        }
                        by_val = Some(v.trim().to_owned());
                    } else if let Some(v) = trimmed.strip_prefix("- at:") {
                        if at_val.is_some() {
                            non_canonical = true;
                        }
                        at_val = Some(v.trim().to_owned());
                    } else if let Some(s) = trimmed.strip_prefix("- request-sha256:") {
                        if bound_req_sha.is_some() {
                            return Some(format!(
                                "base stage gate: {run_and_gate} has duplicate `request-sha256` lines; mutating tools remain denied"
                            ));
                        }
                        bound_req_sha = Some(s.trim().to_owned());
                    } else if trimmed.starts_with("- note:")
                        || trimmed.starts_with("- required-verifier:")
                        || trimmed.starts_with("- evidence-path:")
                        || trimmed.starts_with("- evidence-sha256:")
                        || trimmed.starts_with("- git-head:")
                        || trimmed.starts_with("- signature-alg:")
                        || trimmed.starts_with("- signature:")
                    {
                        // Recognized optional canonical fields.
                    } else {
                        non_canonical = true;
                    }
                }
                if non_canonical {
                    return Some(format!(
                        "base stage gate: {run_and_gate} contains non-canonical lines; mutating tools remain denied"
                    ));
                }
                if let Some(sha) = bound_req_sha {
                    if !crate::integrity::constant_time_eq(sha.as_bytes(), req_sha.as_bytes()) {
                        return Some(format!(
                            "base stage gate: {run_and_gate} verdict lacks matching `request-sha256` binding ({req_sha}); record a valid verdict via `base approve`"
                        ));
                    }
                    match verdict.as_deref() {
                        Some("approved") => continue,
                        Some("denied") => {
                            return Some(format!(
                                "base stage gate: {run_and_gate} was denied; stop execution instead of mutating project files"
                            ));
                        }
                        _ => {
                            return Some(format!(
                                "base stage gate: {run_and_gate} has a malformed verdict artifact; mutating tools remain denied"
                            ));
                        }
                    }
                }
                let legacy_committed_ok = has_header
                    && verdict.as_deref() == Some("approved")
                    && gate_val.as_deref() == Some(gate_id.as_str())
                    && run_val.as_deref() == Some(run_slug)
                    && by_val.as_deref().is_some_and(|v| !v.is_empty())
                    && at_val
                        .as_deref()
                        .is_some_and(|v| chrono::DateTime::parse_from_rfc3339(v).is_ok())
                    && is_committed_unmodified_in_git_head(project_root, &response_project_rel);
                if legacy_committed_ok {
                    continue;
                }
                return Some(format!(
                    "base stage gate: {run_and_gate} verdict lacks matching `request-sha256` binding ({req_sha}); record a valid verdict via `base approve`"
                ));
            }
            return Some(format!(
                "base stage gate: {run_and_gate} awaits a human verdict ({pending} has no response). Record one from your own terminal: `base approve {}` or `base approve {} --deny`. Mutating tools stay denied until the verdict artifact exists.",
                run_and_gate, run_and_gate
            ));
        }
    }
    None
}

fn is_committed_unmodified_in_git_head(project_root: &Path, rel_path: &str) -> bool {
    let Ok(cat) = std::process::Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["cat-file", "-e", &format!("HEAD:{rel_path}")])
        .output()
    else {
        return false;
    };
    if !cat.status.success() {
        return false;
    }
    let Ok(diff) = std::process::Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["diff", "--quiet", "HEAD", "--", rel_path])
        .output()
    else {
        return false;
    };
    diff.status.success()
}

fn run_and_gate(runs: &Path, request: &Path, gate_id: &str) -> String {
    let slug = request
        .strip_prefix(runs)
        .ok()
        .and_then(|rel| rel.components().next())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{slug} {gate_id}")
}

fn extract_tool_call(event: &Value) -> (String, &Value) {
    if let Some(name) = event.pointer("/toolCall/name").and_then(Value::as_str) {
        let args = event.pointer("/toolCall/args").unwrap_or(&Value::Null);
        if name.eq_ignore_ascii_case("call_mcp_tool") {
            let server = args
                .get("ServerName")
                .or_else(|| args.get("serverName"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let tool = args
                .get("ToolName")
                .or_else(|| args.get("toolName"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let inner = args
                .get("Arguments")
                .or_else(|| args.get("arguments"))
                .unwrap_or(args);
            return (format!("mcp_{server}_{tool}"), inner);
        }
        return (name.to_owned(), args);
    }
    if let Some(name) = event.get("tool_name").and_then(Value::as_str) {
        let input = event.get("tool_input").unwrap_or(&Value::Null);
        return (name.to_owned(), input);
    }
    (String::new(), event)
}

fn extract_command<'a>(input: &'a Value, event: &'a Value) -> &'a str {
    input
        .get("command")
        .or_else(|| input.get("CommandLine"))
        .or_else(|| input.get("commandLine"))
        .or_else(|| input.get("cmd"))
        .or_else(|| event.get("command"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

#[cfg(test)]
fn approval_artifact_write_reason(event: &Value, project_root: &Path) -> Option<String> {
    let config = Config::load(project_root).ok()?;
    approval_artifact_write_reason_with_config(
        event,
        &config,
        Some(project_root),
        Some(project_root),
    )
}

fn approval_artifact_write_reason_with_config(
    event: &Value,
    config: &Config,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<String> {
    let approvals: Vec<String> = config
        .gates
        .iter()
        .filter(|gate| gate.kind == GateKind::StageApproval && gate.satisfied_by.is_some())
        .map(crate::config::Gate::approval_path)
        .collect();
    if approvals.is_empty() {
        return None;
    }
    let (raw_tool, input) = extract_tool_call(event);
    let tool = raw_tool.to_ascii_lowercase();
    let patch_targeted = input
        .as_str()
        .or_else(|| input.get("patch").and_then(Value::as_str))
        .or_else(|| input.get("input").and_then(Value::as_str))
        .is_some_and(|patch| patch_targets_approval(patch, &approvals, project_root, cwd));
    let targeted = if tool == "apply_patch" {
        patch_targeted
    } else if is_write_file_tool(&raw_tool) {
        patch_targeted
            || path_fields_target_approval(input, None, &approvals, project_root, cwd, true)
    } else if is_shell_tool(&tool) {
        shell_mutates_approval(extract_command(input, event), &approvals, project_root, cwd)
    } else {
        false
    };
    targeted.then(|| {
        "base stage gate: approval verdict artifacts are human-owned and cannot be written or changed by an agent tool; use `base approve` from your own terminal"
            .to_owned()
    })
}

fn patch_targets_approval(
    patch: &str,
    approvals: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> bool {
    collect_patch_paths(patch)
        .into_iter()
        .any(|path| path_targets_approval(path, approvals, project_root, cwd, true))
}

fn path_fields_target_approval(
    value: &Value,
    field: Option<&str>,
    approvals: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
    check_responded_requests: bool,
) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            path_fields_target_approval(
                value,
                Some(&key.to_ascii_lowercase()),
                approvals,
                project_root,
                cwd,
                check_responded_requests,
            )
        }),
        Value::Array(values) => values.iter().any(|value| {
            path_fields_target_approval(
                value,
                field,
                approvals,
                project_root,
                cwd,
                check_responded_requests,
            )
        }),
        Value::String(path)
            if field.is_some_and(|field| field.contains("path") || field.contains("file")) =>
        {
            path_targets_approval(path, approvals, project_root, cwd, check_responded_requests)
        }
        _ => false,
    }
}

fn response_exists_for_request_path(
    cand: &str,
    approvals: &[String],
    project_root: Option<&Path>,
) -> bool {
    let cand_lower = cand.to_ascii_lowercase();
    for approval in approvals {
        let app_lower = approval.to_ascii_lowercase();
        let req_lower = format!("{app_lower}.request");
        let matched = cand_lower == req_lower || cand_lower.ends_with(&format!("/{req_lower}"));
        if !matched || !cand_lower.ends_with(".request") {
            continue;
        }
        let resp_rel = &cand[..cand.len() - ".request".len()];
        if let Some(root) = project_root {
            let resp_disk = root.join(resp_rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            if fs::symlink_metadata(&resp_disk).is_ok() {
                return true;
            }
        }
    }
    false
}

fn path_targets_approval(
    path: &str,
    approvals: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
    check_responded_requests: bool,
) -> bool {
    let mut candidates = resolve_repo_path_candidates(path, project_root, cwd);
    if candidates.is_empty() {
        let fallback = path.trim().replace('\\', "/");
        if !fallback.is_empty() {
            candidates.push(fallback);
        }
    }
    candidates.iter().any(|cand| {
        let cand_lower = cand.to_ascii_lowercase();
        let cand_trim = cand_lower.trim_end_matches('/');
        let rel_base = cand_trim
            .find("/.base/")
            .map(|i| &cand_trim[i + 1..])
            .unwrap_or(cand_trim);
        let after_runs_slug = rel_base
            .strip_prefix(".base/runs/")
            .and_then(|rest| rest.split_once('/').map(|(_, tail)| tail));
        let targets_run_dir = rel_base == ".base/runs"
            || (rel_base.starts_with(".base/runs/")
                && !rel_base[".base/runs/".len()..].is_empty()
                && !rel_base[".base/runs/".len()..].contains('/'));
        let matches_approval = approvals.iter().any(|approval| {
            let app_lower = approval.to_ascii_lowercase();
            cand_lower == app_lower
                || cand_lower.ends_with(&format!("/{app_lower}"))
                || after_runs_slug.is_some_and(|after| {
                    !after.is_empty() && app_lower.starts_with(&format!("{after}/"))
                })
                || (targets_run_dir
                    && project_root.is_some_and(|root| {
                        let base_disk =
                            root.join(rel_base.replace('/', std::path::MAIN_SEPARATOR_STR));
                        if rel_base == ".base/runs" {
                            base_disk.is_dir()
                        } else {
                            let app_disk = approval.replace('/', std::path::MAIN_SEPARATOR_STR);
                            fs::symlink_metadata(base_disk.join(&app_disk)).is_ok()
                                || fs::symlink_metadata(
                                    base_disk.join(format!("{app_disk}.request")),
                                )
                                .is_ok()
                        }
                    }))
        });
        matches_approval
            || (check_responded_requests
                && response_exists_for_request_path(cand, approvals, project_root))
    })
}

fn short_bundle_flag_arg(
    args: &[String],
    idx: usize,
    flag_chars: &[char],
    allowed_prefix_chars: Option<&[char]>,
    allow_bundle_tail: bool,
) -> Option<(String, bool)> {
    let arg = args.get(idx)?.as_str();
    if !arg.starts_with('-') || arg.starts_with("--") || arg.len() < 2 {
        return None;
    }
    let body = &arg[1..];
    for (byte_idx, ch) in body.char_indices() {
        if flag_chars.contains(&ch) {
            let prefix = &body[..byte_idx];
            if let Some(allowed) = allowed_prefix_chars {
                if !prefix.chars().all(|c| allowed.contains(&c)) {
                    return None;
                }
            } else if !prefix.chars().all(|c| c.is_ascii_alphabetic()) {
                return None;
            }
            let suffix = &body[byte_idx + ch.len_utf8()..];
            if !suffix.is_empty() {
                // Bundled boolean eval flags like `node -pe "..."` keep the script in the next argv.
                if allow_bundle_tail && suffix.chars().all(|c| flag_chars.contains(&c)) {
                    if let Some(next) = args.get(idx + 1)
                        && !next.is_empty()
                    {
                        return Some((next.clone(), true));
                    }
                    return None;
                }
                return Some((suffix.to_owned(), false));
            }
            if let Some(next) = args.get(idx + 1)
                && !next.is_empty()
            {
                return Some((next.clone(), true));
            }
            return None;
        }
    }
    None
}

fn collect_interpreter_script_tokens(tokens: &[String]) -> Option<(&str, String)> {
    const PYTHON_BOOL_FLAGS: [char; 14] = [
        'B', 'b', 'd', 'E', 'i', 'I', 'O', 'P', 'q', 's', 'S', 'u', 'v', 'x',
    ];
    const PERL_BOOL_FLAGS: [char; 14] = [
        'a', 'l', 'n', 'p', 's', 'S', 't', 'T', 'u', 'U', 'w', 'W', 'X', 'i',
    ];
    const RUBY_BOOL_FLAGS: [char; 9] = ['a', 'l', 'n', 'p', 's', 'v', 'w', 'd', 'i'];
    let (_, exec, args) = unwrap_command_tokens(tokens)?;
    if exec == "py"
        || exec == "python"
        || exec.starts_with("python3")
        || exec.starts_with("python2")
    {
        let mut scripts = Vec::new();
        let mut idx = 0usize;
        while idx < args.len() {
            let arg = args[idx].as_str();
            if arg == "--" || !arg.starts_with('-') || arg == "-m" || arg.starts_with("-m") {
                break;
            }
            if matches!(arg, "-W" | "-X" | "--check-hash-based-pycs") {
                idx += 2;
                continue;
            }
            if (arg.starts_with("-W") || arg.starts_with("-X")) && arg.len() > 2 {
                idx += 1;
                continue;
            }
            // Handle short bundles ending in `W` or `X` like `python3 -uW once -c ...` or `-uWonce`.
            if !arg.starts_with("--")
                && let Some(pos) = arg[1..].find(['W', 'X'])
                && arg[1..1 + pos]
                    .chars()
                    .all(|c| PYTHON_BOOL_FLAGS.contains(&c))
            {
                if 1 + pos + 1 == arg.len() {
                    idx += 2;
                } else {
                    idx += 1;
                }
                continue;
            }
            if let Some((script, took_next)) =
                short_bundle_flag_arg(args, idx, &['c'], Some(&PYTHON_BOOL_FLAGS), false)
            {
                scripts.push(script);
                idx += if took_next { 2 } else { 1 };
                continue;
            }
            idx += 1;
        }
        if !scripts.is_empty() {
            return Some(("python", scripts.join("\n")));
        }
    } else if matches!(
        exec.as_str(),
        "node" | "nodejs" | "bun" | "deno" | "perl" | "ruby" | "php"
    ) {
        if exec == "deno"
            && args.first().map(String::as_str) == Some("eval")
            && let Some(script) = args.iter().skip(1).find(|a| !a.starts_with('-'))
            && !script.is_empty()
        {
            return Some(("script", script.clone()));
        }
        let short_eval_chars: &[char] = match exec.as_str() {
            "node" | "nodejs" | "bun" => &['e', 'p'],
            "perl" => &['e', 'E'],
            "ruby" => &['e'],
            "php" => &['r'],
            _ => &['e', 'E', 'r'],
        };
        let allowed_prefix: Option<&[char]> = match exec.as_str() {
            "perl" => Some(&PERL_BOOL_FLAGS),
            "ruby" => Some(&RUBY_BOOL_FLAGS),
            _ => None,
        };
        let is_node_family = matches!(exec.as_str(), "node" | "nodejs" | "bun");
        let mut scripts = Vec::new();
        let mut idx = 0usize;
        while idx < args.len() {
            let arg = args[idx].as_str();
            if arg == "--" || !arg.starts_with('-') {
                break;
            }
            if is_node_family
                && matches!(
                    arg,
                    "-r" | "--require"
                        | "--import"
                        | "--loader"
                        | "-C"
                        | "--conditions"
                        | "--env-file"
                        | "--env-file-if-exists"
                        | "--input-type"
                        | "--title"
                        | "--redirect-warnings"
                        | "--diagnostic-dir"
                        | "--icu-data-dir"
                        | "--max-old-space-size"
                        | "--watch-path"
                )
            {
                idx += 2;
                continue;
            }
            if exec == "perl" {
                if matches!(arg, "-I" | "-M" | "-m" | "-C" | "-x" | "-F") {
                    idx += 2;
                    continue;
                }
                if arg.starts_with("-I")
                    || arg.starts_with("-M")
                    || arg.starts_with("-m")
                    || arg.starts_with("-C")
                    || arg.starts_with("-x")
                    || arg.starts_with("-F")
                    || arg.starts_with("-i")
                    || (arg.starts_with('-')
                        && !arg.starts_with("--")
                        && arg[1..].contains('i')
                        && !arg[1..].contains(['e', 'E']))
                {
                    idx += 1;
                    continue;
                }
            }
            if exec == "ruby" {
                if matches!(
                    arg,
                    "-r" | "-I" | "-C" | "-E" | "-F" | "-K" | "-W" | "--encoding"
                ) {
                    idx += 2;
                    continue;
                }
                if arg.starts_with("-r")
                    || arg.starts_with("-I")
                    || arg.starts_with("-C")
                    || arg.starts_with("-E")
                    || arg.starts_with("-F")
                    || arg.starts_with("-K")
                    || arg.starts_with("-W")
                    || arg.starts_with("-i")
                    || (arg.starts_with('-')
                        && !arg.starts_with("--")
                        && arg[1..].contains('i')
                        && !arg[1..].contains('e'))
                {
                    idx += 1;
                    continue;
                }
            }
            // In `node -p -e "..."` / `node --print -e "..."`, `-p`/`--print` is a print toggle, not script.
            if is_node_family
                && matches!(arg, "-p" | "--print")
                && args.get(idx + 1).is_some_and(|next| next.starts_with('-'))
            {
                idx += 1;
                continue;
            }
            if matches!(arg, "--eval" | "--print") {
                if let Some(script) = args.get(idx + 1)
                    && !script.is_empty()
                {
                    scripts.push(script.clone());
                    idx += 2;
                    continue;
                }
            } else if let Some(rest) = arg
                .strip_prefix("--eval=")
                .or_else(|| arg.strip_prefix("--print="))
                .filter(|r| !r.is_empty())
            {
                scripts.push(rest.to_owned());
                idx += 1;
                continue;
            } else if let Some((script, took_next)) =
                short_bundle_flag_arg(args, idx, short_eval_chars, allowed_prefix, is_node_family)
            {
                scripts.push(script);
                idx += if took_next { 2 } else { 1 };
                continue;
            }
            // If an unknown `--flag val` precedes a later eval switch on Node/Bun, skip its value.
            if arg.starts_with("--")
                && !arg.contains('=')
                && args.get(idx + 1).is_some_and(|next| !next.starts_with('-'))
                && args[idx + 2..].iter().any(|later| {
                    matches!(
                        later.as_str(),
                        "-e" | "-p" | "-pe" | "-ep" | "--eval" | "--print"
                    ) || later.starts_with("--eval=")
                        || later.starts_with("--print=")
                })
            {
                idx += 2;
                continue;
            }
            idx += 1;
        }
        if !scripts.is_empty() {
            return Some(("script", scripts.join("\n")));
        }
    }
    None
}

fn extract_quoted_and_path_tokens(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = script.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' || chars[i] == '"' {
            let quote = chars[i];
            i += 1;
            let mut lit = String::new();
            while i < chars.len() && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == quote {
                    lit.push(quote);
                    i += 2;
                } else {
                    lit.push(chars[i]);
                    i += 1;
                }
            }
            if !lit.trim().is_empty() {
                out.push(lit);
            }
            if i < chars.len() {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    for word in split_raw_words_with_redirects(script) {
        if !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

fn script_looks_mutating(script: &str) -> bool {
    let lower = script.to_ascii_lowercase();
    [
        "'w'",
        "\"w\"",
        "'wt'",
        "\"wt\"",
        "'wb'",
        "\"wb\"",
        "'a'",
        "\"a\"",
        "'at'",
        "\"at\"",
        "'ab'",
        "\"ab\"",
        "'w+'",
        "\"w+\"",
        "'r+'",
        "\"r+\"",
        "'x'",
        "\"x\"",
        "'xt'",
        "\"xt\"",
        "'xb'",
        "\"xb\"",
        "'>",
        "\">",
        "'+>",
        "\"+>",
        "write(",
        "writefile",
        "writetextfilesync",
        "file_put_contents",
        "fwrite(",
        "appendfile(",
        "appendfilesync",
        "copyfile(",
        "copyfilesync",
        ".cp(",
        "cpsync(",
        "rmsync",
        "binwrite",
        "writelines",
        "unlink(",
        "unlinksync(",
        "remove(",
        "rmdir(",
        "rmdirsync(",
        "delete(",
        ".rm(",
        ".rm_rf",
        ".rm_r",
        "rename(",
        "renamesync(",
        "replace(",
        "truncate(",
        "truncatesync(",
        "chmod(",
        "chmodsync(",
        "chown(",
        "chownsync(",
        "shutil.",
        "path(",
        "subprocess.",
        "os.system",
        ".exec(",
        ".spawn(",
        ".execfile(",
        "execsync(",
        "spawnsync(",
        "execfilesync(",
        "system(",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn shell_mutates_approval(
    command: &str,
    approvals: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> bool {
    if command.trim().is_empty() {
        return false;
    }
    let is_request_token = |token: &str| -> bool {
        let mut candidates = resolve_repo_path_candidates(token, project_root, cwd);
        if candidates.is_empty() {
            let fallback = token.trim().replace('\\', "/");
            if !fallback.is_empty() {
                candidates.push(fallback);
            }
        }
        candidates.iter().any(|cand| {
            let cleaned = cand.to_ascii_lowercase();
            approvals.iter().any(|approval| {
                let req = format!("{}.request", approval.to_ascii_lowercase());
                (cleaned == req || cleaned.ends_with(&format!("/{req}")))
                    && !response_exists_for_request_path(cand, approvals, project_root)
            })
        })
    };
    match extract_all_shell_segments(command) {
        Ok(parsed) => {
            for seg in &parsed.segments {
                if let Some((_, script)) = collect_interpreter_script_tokens(&seg.tokens) {
                    let tokens = extract_quoted_and_path_tokens(&script);
                    if script_looks_mutating(&script)
                        && tokens.iter().any(|tok| {
                            !is_request_token(tok)
                                && path_targets_approval(tok, approvals, project_root, cwd, true)
                        })
                    {
                        return true;
                    }
                }
                let mutates = seg.has_redirect_write
                    || segment_mutates_files(&seg.tokens)
                    || parsed.mutating_pipelines.contains(&seg.pipeline_id);
                if !mutates {
                    continue;
                }
                for token in &seg.tokens {
                    for cand in shell_token_path_candidates(token) {
                        if !is_request_token(cand)
                            && path_targets_approval(cand, approvals, project_root, cwd, true)
                        {
                            return true;
                        }
                    }
                }
            }
            false
        }
        Err(()) => {
            let lower = command.to_ascii_lowercase();
            if !raw_shell_looks_mutating(&lower) {
                return false;
            }
            split_raw_words_with_redirects(command)
                .into_iter()
                .any(|tok| {
                    let trimmed = tok.trim_matches(|c| matches!(c, '"' | '\''));
                    !is_request_token(trimmed)
                        && path_targets_approval(trimmed, approvals, project_root, cwd, true)
                })
        }
    }
}

fn security_denial_reason(
    event: &Value,
    security: &SecurityPolicy,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<(String, String)> {
    let (tool_name, input) = extract_tool_call(event);
    if let Some(res) = security_mcp_reason(&tool_name, security) {
        return Some(res);
    }
    if let Some(res) = security_path_reason(&tool_name, input, event, security, project_root, cwd) {
        return Some(res);
    }
    let command = extract_command(input, event);
    if !command.is_empty()
        && is_shell_tool(&tool_name)
        && let Some(reason) = security_command_reason(command, security)
    {
        return Some(("security.deny-commands".to_owned(), reason));
    }
    None
}

fn is_shell_tool(raw_tool: &str) -> bool {
    let tool = raw_tool.to_ascii_lowercase();
    tool.is_empty()
        || matches!(
            tool.as_str(),
            "bash"
                | "shell"
                | "shell_command"
                | "run_shell_command"
                | "run_command"
                | "powershell"
                | "pwsh"
        )
}

fn resolve_plugin_mcp_server<'a>(
    raw_server: &'a str,
    configured: &'a std::collections::BTreeMap<String, crate::config::McpServerPolicy>,
) -> String {
    if configured.contains_key(raw_server) {
        return raw_server.to_owned();
    }
    if let Some(after_plugin) = raw_server.strip_prefix("plugin_") {
        let mut keys: Vec<&str> = configured.keys().map(String::as_str).collect();
        keys.sort_by_key(|key| std::cmp::Reverse(key.len()));
        for cfg in keys {
            let underscored = cfg.replace('-', "_");
            if after_plugin.ends_with(&format!("_{cfg}"))
                || after_plugin.ends_with(&format!("_{underscored}"))
            {
                return cfg.to_owned();
            }
        }
        if let Some((_, rest)) = after_plugin.split_once('_')
            && !rest.is_empty()
        {
            return rest.to_owned();
        }
    }
    raw_server.to_owned()
}

fn split_once_ascii_icase<'a>(haystack: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let n = needle.as_bytes();
    if n.is_empty() || haystack.len() < n.len() {
        return None;
    }
    let idx = haystack
        .as_bytes()
        .windows(n.len())
        .position(|w| w.eq_ignore_ascii_case(n))?;
    Some((&haystack[..idx], &haystack[idx + n.len()..]))
}

fn strip_prefix_ascii_icase<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &s[prefix.len()..])
}

fn parse_mcp_server_and_tool(
    raw_tool: &str,
    configured: &std::collections::BTreeMap<String, crate::config::McpServerPolicy>,
) -> Option<(String, String)> {
    if let Some(rest) = strip_prefix_ascii_icase(raw_tool, "mcp__") {
        let (server, tool) = rest.split_once("__")?;
        return Some((
            resolve_plugin_mcp_server(&server.to_ascii_lowercase(), configured),
            tool.to_owned(),
        ));
    }
    if let Some((server, tool)) = split_once_ascii_icase(raw_tool, "-mcp-server-") {
        return Some((
            resolve_plugin_mcp_server(&server.to_ascii_lowercase(), configured),
            tool.to_owned(),
        ));
    }
    if let Some(rest) = strip_prefix_ascii_icase(raw_tool, "mcp_") {
        let mut servers: Vec<&str> = configured.keys().map(String::as_str).collect();
        servers.sort_by_key(|key| std::cmp::Reverse(key.len()));
        for server in &servers {
            let exact = format!("{server}_");
            let underscored = format!("{}_", server.replace('-', "_"));
            if let Some(tool) = strip_prefix_ascii_icase(rest, &exact)
                .or_else(|| strip_prefix_ascii_icase(rest, &underscored))
            {
                return Some(((*server).to_owned(), tool.to_owned()));
            }
            if let Some(after_plugin) = strip_prefix_ascii_icase(rest, "plugin_") {
                let mid_exact = format!("_{server}_");
                let mid_under = format!("_{}_", server.replace('-', "_"));
                if let Some((_, tool)) = split_once_ascii_icase(after_plugin, &mid_exact)
                    .or_else(|| split_once_ascii_icase(after_plugin, &mid_under))
                {
                    return Some(((*server).to_owned(), tool.to_owned()));
                }
            }
        }
        if let Some(after_plugin) = strip_prefix_ascii_icase(rest, "plugin_")
            && let Some((ns, after_ns)) = after_plugin.split_once('_')
            && let Some((srv, tool)) = after_ns.split_once('_')
        {
            return Some((
                resolve_plugin_mcp_server(
                    &format!("plugin_{ns}_{srv}").to_ascii_lowercase(),
                    configured,
                ),
                tool.to_owned(),
            ));
        }
        if let Some((server, tool)) = rest.split_once('_') {
            let server_lower = server.to_ascii_lowercase();
            return Some((
                resolve_plugin_mcp_server(&server_lower, configured),
                tool.to_owned(),
            ));
        }
    }
    None
}

fn mcp_word_segments(tool: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for ch in tool.chars() {
        if !ch.is_ascii_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        prev_lower = ch.is_ascii_lowercase();
        current.push(ch.to_ascii_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn is_read_only_mcp_tool(tool: &str) -> bool {
    let lower = tool.to_ascii_lowercase();
    const MUTATING_KEYWORDS: [&str; 27] = [
        "delete", "drop", "purge", "write", "create", "update", "remove", "destroy", "exec",
        "execute", "run", "push", "merge", "patch", "modify", "set", "post", "put", "exfil",
        "kill", "reset", "revoke", "approve", "grant", "upload", "mkdir", "rmdir",
    ];
    let segments = mcp_word_segments(tool);
    if segments
        .iter()
        .any(|tok| MUTATING_KEYWORDS.contains(&tok.as_str()))
    {
        return false;
    }
    const EXACT: [&str; 10] = [
        "status", "whoami", "me", "ping", "health", "get", "list", "read", "search", "find",
    ];
    if EXACT.contains(&lower.as_str()) {
        return true;
    }
    const PREFIXES: [&str; 17] = [
        "get_",
        "list_",
        "read_",
        "search_",
        "find_",
        "fetch_",
        "describe_",
        "show_",
        "view_",
        "query_",
        "inspect_",
        "check_",
        "stat_",
        "diff_",
        "log_",
        "count_",
        "lookup_",
    ];
    PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
}

fn security_mcp_reason(raw_tool: &str, security: &SecurityPolicy) -> Option<(String, String)> {
    if security.mcp.is_empty() {
        return None;
    }
    let (server, tool) = parse_mcp_server_and_tool(raw_tool, &security.mcp)?;
    let tool_lower = tool.to_ascii_lowercase();
    let policy = security.mcp.get(&server)?;
    let rule = format!("security.mcp.{server}");

    if policy
        .deny_tools
        .iter()
        .any(|glob| tool_glob_match(glob, &tool_lower))
    {
        return Some((
            rule.clone(),
            format!(
                "base security policy: MCP tool `{server}/{tool}` is denied by {rule}.deny-tools"
            ),
        ));
    }

    let explicitly_allowed = policy
        .allow_tools
        .iter()
        .any(|glob| tool_glob_match(glob, &tool_lower));
    match policy.mode {
        McpAccessMode::Unrestricted => None,
        McpAccessMode::Allowlist if !explicitly_allowed => Some((
            rule.clone(),
            format!(
                "base security policy: MCP tool `{server}/{tool}` is not in {rule}.allow-tools (mode = allowlist)"
            ),
        )),
        McpAccessMode::ReadOnly if !explicitly_allowed && !is_read_only_mcp_tool(&tool) => Some((
            rule.clone(),
            format!(
                "base security policy: MCP tool `{server}/{tool}` is blocked by {rule} (mode = read-only)"
            ),
        )),
        _ => None,
    }
}

fn is_write_file_tool(raw_tool: &str) -> bool {
    let tool_lower = raw_tool.to_ascii_lowercase();
    if matches!(
        tool_lower.as_str(),
        "write"
            | "edit"
            | "multiedit"
            | "notebookedit"
            | "notebook_edit"
            | "apply_patch"
            | "write_file"
            | "write_to_file"
            | "create_file"
            | "replace"
            | "edit_file"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "delete_file"
            | "delete"
    ) || github_branch_write_tool(&tool_lower)
    {
        return true;
    }
    let empty_map = std::collections::BTreeMap::new();
    if let Some((_, mcp_tool)) = parse_mcp_server_and_tool(raw_tool, &empty_map) {
        return !is_read_only_mcp_tool(&mcp_tool);
    }
    false
}

fn strip_file_uri(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = strip_prefix_ascii_icase(trimmed, "file:///") {
        // Windows `file:///C:/...` -> `C:/...`; POSIX `file:///tmp/...` -> `/tmp/...`
        if rest.as_bytes().get(1) == Some(&b':') {
            return rest;
        }
        return &trimmed[7..];
    }
    if let Some(rest) = strip_prefix_ascii_icase(trimmed, "file://localhost/") {
        if rest.as_bytes().get(1) == Some(&b':') {
            return rest;
        }
        // Preserve leading `/` right before `rest`.
        let slash_idx = trimmed.len() - rest.len() - 1;
        return &trimmed[slash_idx..];
    }
    if let Some(rest) = strip_prefix_ascii_icase(trimmed, "file://") {
        return rest;
    }
    trimmed
}

fn resolve_repo_path_candidates(
    raw: &str,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Vec<String> {
    let raw = strip_file_uri(raw);
    let mut candidates = Vec::new();
    let Some(normalized) = normalize_repo_path_from_cwd(raw, project_root, cwd) else {
        return candidates;
    };
    if let Some(root) = project_root {
        let disk_path = if normalized.is_empty() {
            root.to_path_buf()
        } else {
            normalized
                .split('/')
                .fold(root.to_path_buf(), |acc, part| acc.join(part))
        };
        let mut cursor = disk_path.as_path();
        let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
        loop {
            if let Ok(canon) = fs::canonicalize(cursor) {
                let mut resolved = canon;
                for part in tail.iter().rev() {
                    resolved.push(part);
                }
                if let Some(canon_rel) = normalize_repo_path_from_cwd(
                    &resolved.to_string_lossy(),
                    Some(root),
                    Some(root),
                ) && canon_rel != normalized
                {
                    candidates.push(canon_rel);
                }
                break;
            }
            let Some(file_name) = cursor.file_name() else {
                break;
            };
            tail.push(file_name);
            let Some(parent) = cursor.parent() else {
                break;
            };
            cursor = parent;
        }
    }
    if !normalized.is_empty() {
        candidates.push(normalized);
    }
    candidates
}

fn matches_any_path_glob(
    raw: &str,
    globs: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<String> {
    if globs.is_empty() {
        return None;
    }
    resolve_repo_path_candidates(raw, project_root, cwd)
        .into_iter()
        .find(|cand| globs.iter().any(|glob| glob_match(glob, cand)))
}

fn collect_input_paths<'a>(
    value: &'a Value,
    field: Option<&str>,
    include_pattern_fields: bool,
    out: &mut Vec<&'a str>,
) {
    match value {
        Value::Object(map) => {
            for (key, val) in map {
                collect_input_paths(
                    val,
                    Some(&key.to_ascii_lowercase()),
                    include_pattern_fields,
                    out,
                );
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_input_paths(item, field, include_pattern_fields, out);
            }
        }
        Value::String(text)
            if field.is_some_and(|key| {
                key.contains("path")
                    || key.contains("file")
                    || key.contains("dir")
                    || key.contains("target")
                    || key.contains("folder")
                    || key.contains("include")
                    || key.contains("glob")
                    || key.contains("dest")
                    || key.contains("src")
                    || key.contains("source")
                    || key.contains("uri")
                    || key.contains("url")
                    || (include_pattern_fields && key == "pattern")
            }) =>
        {
            out.push(text.as_str());
        }
        _ => {}
    }
}

fn collect_patch_paths(patch: &str) -> Vec<&str> {
    let mut paths = Vec::new();
    for line in patch.lines() {
        let trimmed = line.trim();
        for prefix in [
            "*** Add File: ",
            "*** Update File: ",
            "*** Delete File: ",
            "*** Move to: ",
        ] {
            if let Some(path) = trimmed.strip_prefix(prefix) {
                paths.push(path);
            }
        }
    }
    paths
}

fn shell_token_path_candidates(token: &str) -> Vec<&str> {
    let mut cands = Vec::new();
    let stripped = token
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches("1>>")
        .trim_start_matches("2>>")
        .trim_start_matches("1>")
        .trim_start_matches("2>")
        .trim_start_matches("&>")
        .trim_start_matches(">>")
        .trim_start_matches(['>', '<']);
    if !stripped.is_empty() {
        cands.push(stripped);
        if let Some((_, rhs)) = stripped.split_once('=')
            && !rhs.is_empty()
        {
            cands.push(rhs);
        }
    }
    cands
}

fn command_exec_looks_mutating(exec: &str, args: &[String]) -> bool {
    if matches!(
        exec,
        "rm" | "rmdir"
            | "mv"
            | "cp"
            | "rsync"
            | "chmod"
            | "chown"
            | "touch"
            | "truncate"
            | "dd"
            | "ln"
            | "install"
            | "patch"
            | "apply_patch"
            | "tee"
            | "sed"
            | "set-content"
            | "sc"
            | "out-file"
            | "add-content"
            | "ac"
            | "new-item"
            | "ni"
            | "remove-item"
            | "ri"
            | "move-item"
            | "mi"
            | "copy-item"
            | "ci"
            | "clear-content"
            | "clc"
    ) {
        return true;
    }
    if exec == "curl"
        && args.iter().any(|a| {
            a == "--remote-name"
                || a == "--remote-name-all"
                || a == "--output"
                || a.starts_with("--output=")
                || (a.starts_with('-')
                    && !a.starts_with("--")
                    && a.chars().skip(1).any(|c| c == 'o' || c == 'O'))
        })
    {
        return true;
    }
    if exec == "wget"
        && !args
            .iter()
            .any(|a| a == "--spider" || a == "-O-" || a.ends_with("=-"))
    {
        return true;
    }
    if exec == "tar"
        && args.iter().enumerate().any(|(idx, a)| {
            (a.starts_with('-')
                && (a.contains('x')
                    || a.contains('c')
                    || a.contains('r')
                    || a.contains('u')
                    || a == "--extract"
                    || a == "--create"
                    || a == "--get"))
                || (idx == 0
                    && !a.starts_with('-')
                    && !a.contains('/')
                    && !a.contains('.')
                    && a.bytes().all(|b| b"xcrutvzfjbJkp".contains(&b))
                    && (a.contains('x') || a.contains('c') || a.contains('r') || a.contains('u')))
        })
    {
        return true;
    }
    if exec == "unzip"
        && !args
            .iter()
            .any(|a| matches!(a.as_str(), "-l" | "-v" | "-t" | "-p" | "-Z"))
    {
        return true;
    }
    if exec == "find"
        && args.iter().any(|a| {
            matches!(
                a.as_str(),
                "-exec"
                    | "-execdir"
                    | "-delete"
                    | "-fprint"
                    | "-fprint0"
                    | "-fprintf"
                    | "-fls"
                    | "-ok"
                    | "-okdir"
            )
        })
    {
        return true;
    }
    if matches!(exec, "perl" | "ruby")
        && args.iter().any(|a| {
            a == "-i"
                || (a.starts_with("-i") && !a.starts_with("--"))
                || (a.starts_with('-')
                    && !a.starts_with("--")
                    && a[1..].find('i').is_some_and(|pos| {
                        a[1..1 + pos].chars().all(|c| {
                            matches!(
                                c,
                                'p' | 'n'
                                    | 'a'
                                    | 'l'
                                    | 's'
                                    | 'w'
                                    | 'W'
                                    | 't'
                                    | 'T'
                                    | 'u'
                                    | 'v'
                                    | 'd'
                                    | '0'..='7'
                            )
                        })
                    }))
        })
    {
        return true;
    }
    if exec == "git" {
        let git = parse_git_invocation(args);
        if let Some(sub) = git.subcmd {
            for (kv, is_config_env) in &git.config_kvs {
                if let Some(after_alias) = strip_prefix_ascii_icase(kv, "alias.") {
                    let (alias_name, rhs) = after_alias
                        .split_once('=')
                        .map(|(n, v)| (n.trim(), v.trim()))
                        .unwrap_or((after_alias.trim(), ""));
                    if !alias_name.is_empty() && alias_name.eq_ignore_ascii_case(sub) {
                        if *is_config_env {
                            return true;
                        }
                        if let Some(shell_body) = rhs.strip_prefix('!') {
                            let body_lower = shell_body.to_ascii_lowercase();
                            let unescaped = body_lower.replace('\\', "");
                            if raw_shell_looks_mutating(&body_lower)
                                || raw_shell_looks_mutating(&unescaped)
                            {
                                return true;
                            }
                        } else if let Ok(rhs_tokens) = shell_words::split(rhs)
                            && !rhs_tokens.is_empty()
                        {
                            let alias_exec = normalized_exec_name(&rhs_tokens[0]);
                            if matches!(
                                alias_exec.as_str(),
                                "rm" | "mv" | "checkout" | "restore" | "clean" | "apply" | "reset"
                            ) {
                                return true;
                            }
                        }
                    }
                }
            }
            return matches!(
                sub,
                "rm" | "mv" | "checkout" | "restore" | "clean" | "apply" | "reset"
            );
        }
        return false;
    }
    false
}

fn segment_mutates_files(tokens: &[String]) -> bool {
    let Some((_, exec, args)) = unwrap_command_tokens(tokens) else {
        return false;
    };
    command_exec_looks_mutating(&exec, args)
}

fn is_raw_mutating_keyword(w: &str) -> bool {
    matches!(
        w,
        "rm" | "rmdir"
            | "mv"
            | "cp"
            | "rsync"
            | "ln"
            | "install"
            | "curl"
            | "wget"
            | "tar"
            | "unzip"
            | "tee"
            | "sed"
            | "chmod"
            | "chown"
            | "touch"
            | "truncate"
            | "dd"
            | "patch"
            | "apply_patch"
            | "set-content"
            | "out-file"
            | "add-content"
            | "new-item"
            | "remove-item"
            | "move-item"
            | "copy-item"
            | "clear-content"
            | "xargs"
            | "python"
            | "python3"
            | "py"
            | "node"
            | "nodejs"
            | "bun"
            | "deno"
            | "perl"
            | "ruby"
            | "php"
            | "writefile"
            | "file_put_contents"
            | "appendfilesync"
            | "copyfilesync"
            | "rmsync"
    ) || w.starts_with("python3")
        || w.starts_with("python2")
}

fn raw_shell_looks_mutating(lower: &str) -> bool {
    if lower.contains('>') {
        return true;
    }
    if lower
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .any(is_raw_mutating_keyword)
    {
        return true;
    }
    split_raw_words_with_redirects(lower)
        .iter()
        .any(|w| is_raw_mutating_keyword(&normalized_exec_name(w)))
}

fn security_path_reason(
    raw_tool: &str,
    input: &Value,
    event: &Value,
    security: &SecurityPolicy,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<(String, String)> {
    if security.deny_read_paths.is_empty() && security.protected_paths.is_empty() {
        return None;
    }
    let tool = raw_tool.to_ascii_lowercase();
    let command = extract_command(input, event);
    if !command.is_empty() && is_shell_tool(&tool) {
        return match extract_all_shell_segments(command) {
            Ok(parsed) => {
                for seg in &parsed.segments {
                    if let Some((_, script)) = collect_interpreter_script_tokens(&seg.tokens) {
                        let script_mutates = script_looks_mutating(&script);
                        for tok in extract_quoted_and_path_tokens(&script) {
                            if let Some(matched) = matches_any_path_glob(
                                &tok,
                                &security.deny_read_paths,
                                project_root,
                                cwd,
                            ) {
                                return Some((
                                    "security.deny-read-paths".to_owned(),
                                    format!(
                                        "base security policy: interpreter access to `{matched}` is denied by security.deny-read-paths"
                                    ),
                                ));
                            }
                            if script_mutates
                                && let Some(matched) = matches_any_path_glob(
                                    &tok,
                                    &security.protected_paths,
                                    project_root,
                                    cwd,
                                )
                            {
                                return Some((
                                    "security.protected-paths".to_owned(),
                                    format!(
                                        "base security policy: interpreter modification of `{matched}` is denied by security.protected-paths"
                                    ),
                                ));
                            }
                        }
                    }
                    let mutates = seg.has_redirect_write
                        || segment_mutates_files(&seg.tokens)
                        || parsed.mutating_pipelines.contains(&seg.pipeline_id);
                    for token in &seg.tokens {
                        for cand in shell_token_path_candidates(token) {
                            if let Some(matched) = matches_any_path_glob(
                                cand,
                                &security.deny_read_paths,
                                project_root,
                                cwd,
                            ) {
                                return Some((
                                    "security.deny-read-paths".to_owned(),
                                    format!(
                                        "base security policy: shell access to `{matched}` is denied by security.deny-read-paths"
                                    ),
                                ));
                            }
                            if mutates
                                && let Some(matched) = matches_any_path_glob(
                                    cand,
                                    &security.protected_paths,
                                    project_root,
                                    cwd,
                                )
                            {
                                return Some((
                                    "security.protected-paths".to_owned(),
                                    format!(
                                        "base security policy: shell modification of `{matched}` is denied by security.protected-paths"
                                    ),
                                ));
                            }
                        }
                    }
                }
                None
            }
            Err(()) => {
                // Fail closed on malformed quotes by scanning raw tokens.
                let lower = command.to_ascii_lowercase();
                let mutates = raw_shell_looks_mutating(&lower);
                for word in split_raw_words_with_redirects(command) {
                    for cand in shell_token_path_candidates(&word) {
                        if let Some(matched) = matches_any_path_glob(
                            cand,
                            &security.deny_read_paths,
                            project_root,
                            cwd,
                        ) {
                            return Some((
                                "security.deny-read-paths".to_owned(),
                                format!(
                                    "base security policy: shell access to `{matched}` is denied by security.deny-read-paths"
                                ),
                            ));
                        }
                        if mutates
                            && let Some(matched) = matches_any_path_glob(
                                cand,
                                &security.protected_paths,
                                project_root,
                                cwd,
                            )
                        {
                            return Some((
                                "security.protected-paths".to_owned(),
                                format!(
                                    "base security policy: shell modification of `{matched}` is denied by security.protected-paths"
                                ),
                            ));
                        }
                    }
                }
                None
            }
        };
    }

    let is_write = is_write_file_tool(raw_tool);
    let include_pattern = matches!(tool.as_str(), "glob" | "find_by_name");
    let mut paths = Vec::new();
    collect_input_paths(input, None, include_pattern, &mut paths);
    if let Some(patch) = input
        .as_str()
        .or_else(|| input.get("patch").and_then(Value::as_str))
        .or_else(|| input.get("input").and_then(Value::as_str))
    {
        paths.extend(collect_patch_paths(patch));
    }

    for raw_path in paths {
        if let Some(matched) =
            matches_any_path_glob(raw_path, &security.deny_read_paths, project_root, cwd)
        {
            return Some((
                "security.deny-read-paths".to_owned(),
                format!(
                    "base security policy: access to `{matched}` is denied by security.deny-read-paths"
                ),
            ));
        }
        if is_write
            && let Some(matched) =
                matches_any_path_glob(raw_path, &security.protected_paths, project_root, cwd)
        {
            return Some((
                "security.protected-paths".to_owned(),
                format!(
                    "base security policy: modification of `{matched}` is denied by security.protected-paths"
                ),
            ));
        }
    }
    None
}

fn normalized_exec_name(token: &str) -> String {
    let unified = token.replace('\\', "/");
    let base = unified
        .rsplit('/')
        .next()
        .unwrap_or(&unified)
        .to_ascii_lowercase();
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".cmd"))
        .or_else(|| base.strip_suffix(".bat"))
        .or_else(|| base.strip_suffix(".ps1"))
        .unwrap_or(&base)
        .to_owned()
}

fn is_wrapper_command(exec: &str) -> bool {
    matches!(
        exec,
        "sudo"
            | "doas"
            | "env"
            | "command"
            | "nohup"
            | "time"
            | "exec"
            | "nice"
            | "stdbuf"
            | "timeout"
            | "ionice"
            | "chrt"
            | "setsid"
    )
}

fn wrapper_short_value_chars(exec: &str) -> &'static [u8] {
    match exec {
        "sudo" | "doas" => b"ugChprtDURTac",
        "env" => b"uCSP",
        "exec" => b"a",
        "nice" => b"n",
        "stdbuf" => b"ioe",
        "timeout" => b"ks",
        "ionice" | "chrt" => b"cnp",
        _ => b"",
    }
}

fn wrapper_flag_takes_value(exec: &str, flag: &str) -> bool {
    if flag.contains('=') {
        return false;
    }
    let exact = match exec {
        "sudo" | "doas" => matches!(
            flag,
            "-u" | "--user"
                | "-g"
                | "--group"
                | "-C"
                | "--close-from"
                | "-h"
                | "--host"
                | "-p"
                | "--prompt"
                | "-r"
                | "--role"
                | "-t"
                | "--type"
                | "-D"
                | "--chdir"
                | "-U"
                | "--other-user"
                | "-R"
                | "--chroot"
                | "-T"
                | "--command-timeout"
                | "-a"
                | "--auth"
                | "-c"
                | "--login-class"
        ),
        "env" => matches!(
            flag,
            "-u" | "--unset" | "-C" | "--chdir" | "-S" | "--split-string" | "--argv0" | "-P"
        ),
        "exec" => matches!(flag, "-a"),
        "nice" => matches!(flag, "-n" | "--adjustment"),
        "stdbuf" => matches!(
            flag,
            "-i" | "--input" | "-o" | "--output" | "-e" | "--error"
        ),
        "timeout" => matches!(flag, "-k" | "--kill-after" | "-s" | "--signal"),
        "ionice" | "chrt" => matches!(flag, "-c" | "--class" | "-n" | "--classdata" | "-p"),
        _ => false,
    };
    if exact {
        return true;
    }
    let short_chars = wrapper_short_value_chars(exec);
    if !short_chars.is_empty() && flag.starts_with('-') && !flag.starts_with("--") && flag.len() > 2
    {
        let bytes = flag.as_bytes();
        for (pos, &ch) in bytes[1..].iter().enumerate() {
            if short_chars.contains(&ch) {
                // Next argv is consumed only when the value-taking short char is at the end of the bundle.
                return pos + 2 == bytes.len();
            }
        }
    }
    false
}

fn xargs_flag_takes_value(flag: &str) -> bool {
    !flag.contains('=')
        && matches!(
            flag,
            "-n" | "--max-args"
                | "-L"
                | "--max-lines"
                | "-l"
                | "-I"
                | "--replace"
                | "-P"
                | "--max-procs"
                | "-d"
                | "--delimiter"
                | "-E"
                | "--eof"
                | "-a"
                | "--arg-file"
                | "-s"
                | "--max-chars"
                | "-J"
        )
}

fn unwrap_xargs_args(args: &[String]) -> &[String] {
    let mut idx = 0usize;
    while idx < args.len() && args[idx].starts_with('-') {
        let flag = args[idx].as_str();
        idx += 1;
        if flag == "--" {
            break;
        }
        if xargs_flag_takes_value(flag) && idx < args.len() {
            idx += 1;
        }
    }
    &args[idx..]
}

fn skip_wrapper_args(exec: &str, tokens: &[String], idx: &mut usize) {
    let mut skipped_positional = false;
    while *idx < tokens.len() {
        let arg = &tokens[*idx];
        if arg == "--" {
            *idx += 1;
            break;
        }
        if arg.starts_with('-') {
            *idx += 1;
            if wrapper_flag_takes_value(exec, arg) && *idx < tokens.len() {
                *idx += 1;
            }
            continue;
        }
        if arg.contains('=') {
            *idx += 1;
            continue;
        }
        if !skipped_positional
            && exec == "timeout"
            && (arg
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || c == '+')
                || (arg.starts_with('.')
                    && arg[1..].chars().next().is_some_and(|c| c.is_ascii_digit()))
                || arg.eq_ignore_ascii_case("infinity")
                || arg.eq_ignore_ascii_case("inf"))
        {
            skipped_positional = true;
            *idx += 1;
            continue;
        }
        if !skipped_positional
            && exec == "chrt"
            && !arg.is_empty()
            && arg.chars().all(|c| c.is_ascii_digit())
        {
            skipped_positional = true;
            *idx += 1;
            continue;
        }
        break;
    }
}

fn unwrap_command_tokens_inner(
    tokens: &[String],
    include_xargs: bool,
) -> Option<(usize, String, &[String])> {
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        if tok == "--" {
            idx += 1;
            continue;
        }
        if tok.contains('=') && !tok.starts_with('-') {
            idx += 1;
            continue;
        }
        let exec = normalized_exec_name(tok);
        if exec == "xargs" && include_xargs {
            let rest = unwrap_xargs_args(&tokens[idx + 1..]);
            let consumed = tokens.len() - rest.len();
            idx = consumed;
            continue;
        }
        if is_wrapper_command(&exec) {
            idx += 1;
            skip_wrapper_args(&exec, tokens, &mut idx);
            continue;
        }
        return Some((idx, exec, &tokens[idx + 1..]));
    }
    None
}

fn unwrap_command_tokens(tokens: &[String]) -> Option<(usize, String, &[String])> {
    unwrap_command_tokens_inner(tokens, true)
}

fn segment_uses_xargs(tokens: &[String]) -> bool {
    unwrap_command_tokens_inner(tokens, false).is_some_and(|(_, exec, _)| exec == "xargs")
}

fn expand_short_flag(token: &str) -> Option<Vec<String>> {
    if token.starts_with('-')
        && !token.starts_with("--")
        && token.len() > 2
        && token[1..].chars().all(|c| c.is_ascii_alphabetic())
    {
        return Some(token[1..].chars().map(|c| format!("-{c}")).collect());
    }
    None
}

fn normalize_cmd_path(raw: &str) -> String {
    let slash = raw.replace('\\', "/");
    let mut collapsed = String::with_capacity(slash.len());
    for ch in slash.chars() {
        if ch == '/' && collapsed.ends_with('/') {
            continue;
        }
        collapsed.push(ch);
    }
    while collapsed.len() > 1 && (collapsed.ends_with("/.") || collapsed.ends_with('/')) {
        if collapsed.ends_with("/.") {
            collapsed.truncate(collapsed.len() - 1);
        } else {
            collapsed.pop();
        }
    }
    collapsed
}

fn single_flag_matches(required: &str, arg: &str) -> bool {
    match required {
        "-r" | "-R" | "--recursive" => {
            if matches!(arg, "-r" | "-R" | "--recursive") {
                return true;
            }
            if let Some(parts) = expand_short_flag(arg) {
                return parts.iter().any(|p| p == "-r" || p == "-R");
            }
            false
        }
        "-f" | "--force" => {
            if matches!(
                arg,
                "-f" | "--force" | "--force-with-lease" | "--force-if-includes"
            ) || arg
                .strip_prefix("--force")
                .is_some_and(|rest| rest.starts_with('='))
                || arg
                    .strip_prefix("--force-with-lease")
                    .is_some_and(|rest| rest.starts_with('='))
                || (arg.starts_with('+') && !arg.starts_with("+/") && arg.len() > 1)
            {
                return true;
            }
            if let Some(parts) = expand_short_flag(arg) {
                return parts.iter().any(|p| p == "-f");
            }
            false
        }
        _ => {
            if arg == required {
                return true;
            }
            if required.starts_with("--")
                && arg
                    .strip_prefix(required)
                    .is_some_and(|rest| rest.starts_with('='))
            {
                return true;
            }
            if required.starts_with('-')
                && !required.starts_with("--")
                && required.len() == 2
                && let Some(expanded) = expand_short_flag(arg)
            {
                return expanded.iter().any(|part| part == required);
            }
            false
        }
    }
}

fn arg_tokens_match_required(required: &str, args: &[String]) -> bool {
    if let Some(req_short_flags) = expand_short_flag(required) {
        return req_short_flags
            .iter()
            .all(|flag| arg_tokens_match_required(flag, args));
    }
    if required.contains('/') || required.contains('\\') {
        let norm_req = normalize_cmd_path(required);
        return args
            .iter()
            .any(|arg| !arg.starts_with('-') && normalize_cmd_path(arg) == norm_req);
    }
    args.iter().any(|arg| single_flag_matches(required, arg))
}

fn is_known_boolean_global_flag(flag: &str) -> bool {
    matches!(
        flag,
        "-q" | "--quiet"
            | "-h"
            | "--help"
            | "--version"
            | "--bare"
            | "--no-pager"
            | "-P"
            | "--paginate"
            | "--all"
    )
}

struct GitInvocation<'a> {
    subcmd: Option<&'a str>,
    subcmd_idx: usize,
    config_kvs: Vec<(&'a str, bool)>,
}

fn parse_git_invocation(rest: &[String]) -> GitInvocation<'_> {
    let mut idx = 0usize;
    let mut config_kvs = Vec::new();
    while idx < rest.len() {
        let tok = rest[idx].as_str();
        if tok == "--" {
            idx += 1;
            break;
        }
        if !tok.starts_with('-') {
            break;
        }
        idx += 1;
        if matches!(tok, "-c" | "--config-env")
            && let Some(kv) = rest.get(idx)
        {
            config_kvs.push((kv.as_str(), tok == "--config-env"));
            idx += 1;
            continue;
        }
        if let Some(kv) = tok.strip_prefix("--config-env=")
            && !kv.is_empty()
        {
            config_kvs.push((kv, true));
            continue;
        }
        if let Some(kv) = tok.strip_prefix("-c")
            && !kv.is_empty()
        {
            config_kvs.push((kv, false));
            continue;
        }
        if !tok.contains('=')
            && matches!(tok, "-C" | "--git-dir" | "--work-tree" | "--namespace")
            && idx < rest.len()
        {
            idx += 1;
        }
    }
    GitInvocation {
        subcmd: rest.get(idx).map(String::as_str),
        subcmd_idx: idx,
        config_kvs,
    }
}

fn interpreter_script_matches<F>(tokens: &[String], check_direct: F) -> bool
where
    F: Fn(&[String]) -> bool,
{
    let Some((_, script)) = collect_interpreter_script_tokens(tokens) else {
        return false;
    };
    let extracted = extract_quoted_and_path_tokens(&script);
    for idx in 0..extracted.len() {
        if check_direct(&extracted[idx..]) {
            return true;
        }
    }
    for lit in &extracted {
        if lit
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ';' | '|' | '&'))
            && let Ok(parsed) = extract_all_shell_segments(lit)
            && parsed.segments.iter().any(|seg| check_direct(&seg.tokens))
        {
            return true;
        }
    }
    false
}

fn segment_matches_deny_command_direct(tokens: &[String], pattern: &[String]) -> bool {
    let Some((req_exec_raw, req_rest)) = pattern.split_first() else {
        return false;
    };
    let Some((_, exec, args)) = unwrap_command_tokens(tokens) else {
        return false;
    };
    let req_exec = normalized_exec_name(req_exec_raw);
    if exec != req_exec {
        return false;
    }

    let subcmd_count = req_rest
        .iter()
        .take_while(|tok| !tok.starts_with('-') && !tok.contains('/'))
        .count();
    let req_subcmds = &req_rest[..subcmd_count];
    let req_flags_or_paths = &req_rest[subcmd_count..];

    let mut arg_idx = 0usize;
    for sub in req_subcmds {
        while arg_idx < args.len() && args[arg_idx].starts_with('-') {
            let flag = args[arg_idx].as_str();
            arg_idx += 1;
            if flag == "--" {
                break;
            }
            if !flag.contains('=')
                && !is_known_boolean_global_flag(flag)
                && arg_idx < args.len()
                && !args[arg_idx].starts_with('-')
                && args[arg_idx] != *sub
            {
                arg_idx += 1;
            }
        }
        if arg_idx >= args.len() || args[arg_idx] != *sub {
            return false;
        }
        arg_idx += 1;
    }

    let remaining_args = &args[arg_idx..];
    req_flags_or_paths
        .iter()
        .all(|req| arg_tokens_match_required(req, remaining_args))
}

fn segment_matches_deny_command(tokens: &[String], pattern: &[String]) -> bool {
    segment_matches_deny_command_direct(tokens, pattern)
        || interpreter_script_matches(tokens, |sub_tokens| {
            segment_matches_deny_command_direct(sub_tokens, pattern)
        })
}

fn security_command_reason(command: &str, security: &SecurityPolicy) -> Option<String> {
    if security.deny_commands.is_empty() {
        return None;
    }
    match extract_all_shell_segments(command) {
        Ok(parsed) => {
            for seg in &parsed.segments {
                for pattern in &security.deny_commands {
                    if segment_matches_deny_command(&seg.tokens, pattern) {
                        return Some(format!(
                            "base security policy: command `{}` is denied by security.deny-commands",
                            pattern.join(" ")
                        ));
                    }
                }
            }
            None
        }
        Err(()) => {
            // Fail closed on unbalanced quotes using normalized token/flag matching.
            let words = split_raw_words_with_redirects(command);
            for pattern in &security.deny_commands {
                let Some((req_exec, rest)) = pattern.split_first() else {
                    continue;
                };
                let norm_exec = normalized_exec_name(req_exec);
                if words.iter().any(|w| normalized_exec_name(w) == norm_exec)
                    && rest
                        .iter()
                        .all(|req| arg_tokens_match_required(req, &words))
                {
                    return Some(format!(
                        "base security policy: command `{}` is denied by security.deny-commands",
                        pattern.join(" ")
                    ));
                }
            }
            None
        }
    }
}

#[cfg(test)]
fn denial_reason(
    event: &Value,
    default_branch: &str,
    current_branch: Option<&str>,
) -> Option<String> {
    denial_reason_with_rule(event, default_branch, current_branch).map(|(_, reason)| reason)
}

fn denial_reason_with_rule(
    event: &Value,
    default_branch: &str,
    current_branch: Option<&str>,
) -> Option<(&'static str, String)> {
    let (tool_name, input) = extract_tool_call(event);
    if github_branch_write_tool(&tool_name) {
        let branch = input.get("branch").and_then(Value::as_str)?;
        let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        if branch == default_branch {
            return Some((
                "never-push-default-branch",
                format!(
                    "base standing denial: never write to `{default_branch}` via GitHub MCP; push a feature branch and open a review instead"
                ),
            ));
        }
        return None;
    }
    let command = extract_command(input, event);
    if invokes_base_approve(command) {
        return Some((
            "stage-approval-cli",
            "base stage gate: `base approve` must be run by the human decider from a terminal outside the agent session"
                .to_owned(),
        ));
    }
    if pushes_default_branch(command, default_branch, current_branch) {
        return Some((
            "never-push-default-branch",
            format!("base standing denial: never push directly to `{default_branch}`"),
        ));
    }
    None
}

fn github_branch_write_tool(tool_name: &str) -> bool {
    let mut github_only = std::collections::BTreeMap::new();
    github_only.insert(
        "github".to_owned(),
        crate::config::McpServerPolicy::default(),
    );
    let Some((server, tool)) = parse_mcp_server_and_tool(tool_name, &github_only) else {
        return false;
    };
    if server != "github" {
        return false;
    }
    let tool_lower = tool.to_ascii_lowercase();
    [
        "push_files",
        "create_or_update_file",
        "delete_file",
        "update_file",
    ]
    .iter()
    .any(|operation| tool_lower.ends_with(operation))
}

struct ShellSegment {
    tokens: Vec<String>,
    has_redirect_write: bool,
    pipeline_id: usize,
}

struct ParsedShell {
    segments: Vec<ShellSegment>,
    mutating_pipelines: std::collections::BTreeSet<usize>,
}

fn push_split_raw_words(input: &str, words: &mut Vec<String>) {
    let mut push_unique = |w: String| {
        if !w.is_empty() && !words.contains(&w) {
            words.push(w);
        }
    };
    for raw in input
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '{' | '}'))
        .filter(|w| !w.is_empty())
    {
        let trimmed = raw.trim_matches(|c| matches!(c, '"' | '\''));
        push_unique(trimmed.to_owned());
        if raw.contains('\'') || raw.contains('"') {
            push_unique(raw.replace(['\'', '"'], ""));
        }
        if raw.contains('\\') {
            // Preserve both Windows slash interpretation and POSIX letter-escape removal.
            let stripped = raw.replace(['\'', '"'], "");
            push_unique(stripped.replace('\\', "/"));
            push_unique(stripped.replace('\\', ""));
        }
    }
}

fn collapse_inline_substitutions_once(command: &str) -> String {
    let is_word_adj = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | '\\');
    let chars: Vec<char> = command.chars().collect();
    let mut out = String::with_capacity(command.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '$' && chars.get(i + 1) == Some(&'(') {
            if chars.get(i + 2) == Some(&')') {
                i += 3;
                continue;
            }
            let prev_word = i > 0 && is_word_adj(chars[i - 1]);
            if let Some(end) = scan_command_subst_end(&chars, i + 2) {
                let next_word = chars.get(end + 1).is_some_and(|&ch| is_word_adj(ch));
                if prev_word || next_word {
                    i = end + 1;
                    continue;
                }
            }
        }
        if chars[i] == '`' {
            if chars.get(i + 1) == Some(&'`') {
                i += 2;
                continue;
            }
            let prev_word = i > 0 && is_word_adj(chars[i - 1]);
            let mut k = i + 1;
            while k < chars.len() && chars[k] != '`' {
                if chars[k] == '\\' && k + 1 < chars.len() {
                    k += 1;
                }
                k += 1;
            }
            if k < chars.len() {
                let next_word = chars.get(k + 1).is_some_and(|&ch| is_word_adj(ch));
                if prev_word || next_word {
                    i = k + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn split_raw_words_with_redirects(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    push_split_raw_words(command, &mut words);
    let mut collapsed = command.to_owned();
    for _ in 0..4 {
        let next = collapse_inline_substitutions_once(&collapsed);
        if next == collapsed {
            break;
        }
        collapsed = next;
        push_split_raw_words(&collapsed, &mut words);
    }
    words
}

fn is_shell_exec(exec: &str) -> bool {
    matches!(
        exec,
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "pwsh" | "powershell" | "cmd"
    )
}

fn encode_posix_single_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn skip_env_leading_args(tokens: &[String]) -> &[String] {
    let mut idx = 0usize;
    while idx < tokens.len() {
        let arg = tokens[idx].as_str();
        if arg == "--" {
            return &tokens[idx + 1..];
        }
        if arg.starts_with('-') {
            idx += 1;
            if wrapper_flag_takes_value("env", arg) && idx < tokens.len() {
                idx += 1;
            }
            continue;
        }
        if arg.contains('=') {
            idx += 1;
            continue;
        }
        break;
    }
    &tokens[idx..]
}

fn format_env_split_command(spec: &str, trailing: &[String]) -> String {
    match shell_words::split(spec) {
        Ok(mut words) => {
            words.extend(trailing.iter().cloned());
            let rest = skip_env_leading_args(&words);
            rest.iter()
                .map(|w| encode_posix_single_quoted(w))
                .collect::<Vec<_>>()
                .join(" ")
        }
        Err(_) => {
            let mut parts = vec![spec.to_owned()];
            parts.extend(trailing.iter().cloned());
            parts.join(" ")
        }
    }
}

fn env_split_short_s_pos(arg: &str) -> Option<usize> {
    if !arg.starts_with('-') || arg.starts_with("--") {
        return None;
    }
    for (pos, ch) in arg[1..].char_indices() {
        if ch == 'S' {
            return Some(pos + 1);
        }
        // `-u` / `-C` / `-P` consume any remaining chars in the short bundle as their value.
        if ch == 'u' || ch == 'C' || ch == 'P' {
            return None;
        }
    }
    None
}

fn env_split_string_inner(tokens: &[String]) -> Option<String> {
    let mut idx = 0usize;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        if tok == "--" {
            idx += 1;
            continue;
        }
        if tok.contains('=') && !tok.starts_with('-') {
            idx += 1;
            continue;
        }
        let exec = normalized_exec_name(tok);
        if exec == "env" {
            let mut j = idx + 1;
            while j < tokens.len() {
                let arg = tokens[j].as_str();
                if arg == "--" {
                    break;
                }
                if let Some(val) = arg.strip_prefix("--split-string=") {
                    return Some(format_env_split_command(val, &tokens[j + 1..]));
                }
                if arg == "-S" || arg == "--split-string" {
                    if j + 1 < tokens.len() {
                        return Some(format_env_split_command(&tokens[j + 1], &tokens[j + 2..]));
                    }
                    return None;
                }
                if let Some(pos) = env_split_short_s_pos(arg) {
                    let tail = &arg[pos + 1..];
                    if !tail.is_empty() {
                        return Some(format_env_split_command(tail, &tokens[j + 1..]));
                    } else if j + 1 < tokens.len() {
                        return Some(format_env_split_command(&tokens[j + 1], &tokens[j + 2..]));
                    }
                    return None;
                }
                if arg.starts_with('-') {
                    j += 1;
                    if wrapper_flag_takes_value("env", arg) && j < tokens.len() {
                        j += 1;
                    }
                    continue;
                }
                if arg.contains('=') {
                    j += 1;
                    continue;
                }
                return None;
            }
            return None;
        }
        if is_wrapper_command(&exec) {
            idx += 1;
            skip_wrapper_args(&exec, tokens, &mut idx);
            continue;
        }
        return None;
    }
    None
}

fn subshell_inner_command(tokens: &[String]) -> Option<String> {
    if let Some(split_cmd) = env_split_string_inner(tokens) {
        return Some(split_cmd);
    }
    let (_, exec, args) = unwrap_command_tokens(tokens)?;
    if exec == "git" {
        let git = parse_git_invocation(args);
        if let Some(sub) = git.subcmd {
            for (kv, is_config_env) in &git.config_kvs {
                if !is_config_env
                    && let Some(after_alias) = strip_prefix_ascii_icase(kv, "alias.")
                    && let Some((alias_name, rhs)) = after_alias.split_once('=')
                    && alias_name.trim().eq_ignore_ascii_case(sub)
                {
                    let extra = &args[git.subcmd_idx + 1..];
                    let quoted_extra = extra
                        .iter()
                        .map(|a| encode_posix_single_quoted(a))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let trimmed_rhs = rhs.trim_start();
                    let inner = if let Some(shell_body) = trimmed_rhs.strip_prefix('!') {
                        if quoted_extra.is_empty() {
                            shell_body.to_owned()
                        } else {
                            format!("{shell_body} {quoted_extra}")
                        }
                    } else if quoted_extra.is_empty() {
                        format!("git {trimmed_rhs}")
                    } else {
                        format!("git {trimmed_rhs} {quoted_extra}")
                    };
                    return Some(inner);
                }
            }
        }
        return None;
    }
    if exec == "eval" {
        let rest = if args.first().map(String::as_str) == Some("--") {
            &args[1..]
        } else {
            args
        };
        if !rest.is_empty() {
            return Some(rest.join(" "));
        }
        return None;
    }
    if matches!(
        exec.as_str(),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish"
    ) {
        let mut i = 0;
        while i < args.len() {
            let is_c = matches!(args[i].as_str(), "-c" | "-lc" | "-xc" | "-ec")
                || (args[i].starts_with('-')
                    && !args[i].starts_with("--")
                    && args[i].contains('c'));
            if is_c {
                let mut target_idx = i + 1;
                if args.get(target_idx).map(String::as_str) == Some("--") {
                    target_idx += 1;
                }
                return args.get(target_idx).cloned();
            }
            i += 1;
        }
    } else if exec == "cmd" {
        for (i, arg) in args.iter().enumerate() {
            if arg.eq_ignore_ascii_case("/c") || arg.eq_ignore_ascii_case("/k") {
                let rest = &args[i + 1..];
                if !rest.is_empty() {
                    return Some(rest.join(" "));
                }
            }
        }
    } else if matches!(exec.as_str(), "pwsh" | "powershell") {
        for (i, arg) in args.iter().enumerate() {
            if arg.eq_ignore_ascii_case("-c") || arg.eq_ignore_ascii_case("-command") {
                let rest = &args[i + 1..];
                if !rest.is_empty() {
                    return Some(rest.join(" "));
                }
            }
        }
    }
    None
}

fn active_token_looks_like_windows_path(current: &str, in_double: bool) -> bool {
    let tail = if in_double {
        current.rsplit('"').next().unwrap_or(current)
    } else {
        current
            .rsplit(|c: char| {
                c.is_whitespace()
                    || matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')' | '{' | '}' | '"')
            })
            .next()
            .unwrap_or(current)
    };
    let bytes = tail.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let has_dot_rel = tail.starts_with("./")
        || tail.starts_with(".\\")
        || tail.starts_with("../")
        || tail.starts_with("..\\");
    let has_unc = tail.starts_with("\\\\") || tail.starts_with("//");
    has_drive || has_dot_rel || has_unc
}

fn decode_ansi_c_single_quote(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut i = start;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' {
            return Some((out, i + 1));
        }
        if ch != '\\' {
            out.push(ch);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            return None;
        }
        let esc = chars[i];
        i += 1;
        match esc {
            '\\' | '\'' | '"' | '?' => out.push(esc),
            'a' => out.push('\x07'),
            'b' => out.push('\x08'),
            'e' | 'E' => out.push('\x1b'),
            'f' => out.push('\x0c'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\x0b'),
            'x' | 'u' | 'U' => {
                let max_digits = match esc {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let mut val = 0u32;
                let mut count = 0usize;
                while count < max_digits && i < chars.len() {
                    if let Some(d) = chars[i].to_digit(16) {
                        val = (val << 4) | d;
                        count += 1;
                        i += 1;
                    } else {
                        break;
                    }
                }
                if count == 0 {
                    out.push('\\');
                    out.push(esc);
                } else if esc == 'x' {
                    out.push(char::from(val as u8));
                } else if let Some(decoded) = char::from_u32(val) {
                    out.push(decoded);
                }
            }
            '0'..='7' => {
                let mut val = (esc as u8 - b'0') as u32;
                let mut count = 1usize;
                while count < 3 && i < chars.len() && matches!(chars[i], '0'..='7') {
                    val = (val << 3) | (chars[i] as u8 - b'0') as u32;
                    count += 1;
                    i += 1;
                }
                out.push(char::from((val & 0xff) as u8));
            }
            'c' => {
                if let Some(&ctrl) = chars.get(i) {
                    let b = ctrl as u32;
                    if b <= 0x7f {
                        out.push(char::from((b as u8) & 0x1f));
                    }
                    i += 1;
                } else {
                    out.push('\\');
                    out.push('c');
                }
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    None
}

fn scan_shell_word_for_herestring(
    chars: &[char],
    start: usize,
) -> std::result::Result<Option<(String, usize, bool)>, ()> {
    let mut i = start;
    while i < chars.len() && matches!(chars[i], ' ' | '\t') {
        i += 1;
    }
    if i >= chars.len()
        || matches!(
            chars[i],
            '\n' | '\r' | ';' | '|' | '&' | '(' | ')' | '{' | '}' | '<' | '>' | '#'
        )
    {
        return Ok(None);
    }
    let mut word = String::new();
    let mut saw_any = false;
    let mut all_single_quoted = true;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '(' | ')' | '{' | '}' | '<' | '>') {
            break;
        }
        saw_any = true;
        if ch == '$' && chars.get(i + 1) == Some(&'\'') {
            let Some((decoded, next_i)) = decode_ansi_c_single_quote(chars, i + 2) else {
                return Err(());
            };
            word.push_str(&decoded);
            i = next_i;
            continue;
        }
        if ch == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                word.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err(());
            }
            i += 1;
            continue;
        }
        all_single_quoted = false;
        if ch == '$' && chars.get(i + 1) == Some(&'(') {
            word.push_str("$(");
            i += 2;
            let Some(end) = scan_command_subst_end(chars, i) else {
                return Err(());
            };
            for &sub_ch in &chars[i..end] {
                word.push(sub_ch);
            }
            word.push(')');
            i = end + 1;
            continue;
        }
        if ch == '`' {
            word.push('`');
            i += 1;
            while i < chars.len() && chars[i] != '`' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    word.push(chars[i]);
                    word.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                word.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err(());
            }
            word.push('`');
            i += 1;
            continue;
        }
        if ch == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '$' && chars.get(i + 1) == Some(&'(') {
                    word.push_str("$(");
                    i += 2;
                    let Some(end) = scan_command_subst_end(chars, i) else {
                        return Err(());
                    };
                    for &sub_ch in &chars[i..end] {
                        word.push(sub_ch);
                    }
                    word.push(')');
                    i = end + 1;
                    continue;
                }
                if chars[i] == '`' {
                    word.push('`');
                    i += 1;
                    while i < chars.len() && chars[i] != '`' {
                        if chars[i] == '\\' && i + 1 < chars.len() {
                            word.push(chars[i]);
                            word.push(chars[i + 1]);
                            i += 2;
                            continue;
                        }
                        word.push(chars[i]);
                        i += 1;
                    }
                    if i >= chars.len() {
                        return Err(());
                    }
                    word.push('`');
                    i += 1;
                    continue;
                }
                if chars[i] == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    if matches!(next, '"' | '\\' | '$' | '`' | '\n') {
                        if next != '\n' {
                            word.push(next);
                        }
                        i += 2;
                        continue;
                    }
                }
                word.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err(());
            }
            i += 1;
            continue;
        }
        if ch == '\\' {
            if let Some(&next) = chars.get(i + 1) {
                word.push(next);
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        word.push(ch);
        i += 1;
    }
    if !saw_any {
        return Ok(None);
    }
    Ok(Some((word, i, all_single_quoted)))
}

fn route_stdin_payload_for_pipeline(
    body: String,
    quoted_strictly: bool,
    pipeline_id: usize,
    raw_segments: &[(String, usize, bool)],
    nested_commands: &mut Vec<String>,
    out: &mut Vec<ShellSegment>,
) {
    if body.is_empty() {
        return;
    }
    let feeds_shell = raw_segments.iter().any(|(raw_seg, pid, _)| {
        *pid == pipeline_id
            && shell_words::split(raw_seg).ok().is_some_and(|toks| {
                unwrap_command_tokens(&toks).is_some_and(|(_, exec, _)| is_shell_exec(&exec))
            })
    });
    if feeds_shell {
        nested_commands.push(body);
        return;
    }
    let interp_exec = raw_segments.iter().find_map(|(raw_seg, pid, _)| {
        if *pid != pipeline_id {
            return None;
        }
        let toks = shell_words::split(raw_seg).ok()?;
        let (_, exec, _) = unwrap_command_tokens(&toks)?;
        if exec == "py"
            || exec.starts_with("python")
            || matches!(
                exec.as_str(),
                "node" | "nodejs" | "bun" | "deno" | "perl" | "ruby" | "php"
            )
        {
            Some(exec)
        } else {
            None
        }
    });
    if let Some(exec) = interp_exec {
        let flag = if exec == "py" || exec.starts_with("python") {
            "-c"
        } else if exec == "php" {
            "-r"
        } else {
            "-e"
        };
        out.push(ShellSegment {
            tokens: vec![exec, flag.to_owned(), body],
            has_redirect_write: false,
            pipeline_id,
        });
    } else if raw_segments.iter().any(|(raw_seg, pid, _)| {
        *pid == pipeline_id
            && shell_words::split(raw_seg)
                .ok()
                .is_some_and(|toks| segment_uses_xargs(&toks))
    }) {
        if !quoted_strictly {
            extract_substitutions_only(&body, nested_commands);
        }
        out.push(ShellSegment {
            tokens: vec!["echo".to_owned(), body],
            has_redirect_write: false,
            pipeline_id,
        });
    } else if !quoted_strictly {
        extract_substitutions_only(&body, nested_commands);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CasePhase {
    ExpectIn,
    InPattern { at_start: bool },
    InBody,
}

struct CaseState {
    base_depth: usize,
    phase: CasePhase,
}

fn scan_command_subst_end(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start;
    let mut sub_depth = 1usize;
    let mut sub_single = false;
    let mut sub_ansi_single = false;
    let mut sub_double = false;
    let mut sub_backtick = false;
    let mut at_cmd_pos = true;
    let mut current_word = String::new();
    let mut case_states: Vec<CaseState> = Vec::new();

    let flush_word = |word: &mut String,
                      sub_depth: usize,
                      at_cmd_pos: &mut bool,
                      case_states: &mut Vec<CaseState>| {
        if word.is_empty() {
            return;
        }
        let w = std::mem::take(word);
        if let Some(top) = case_states.last_mut()
            && top.base_depth == sub_depth
        {
            match top.phase {
                CasePhase::ExpectIn => {
                    if w == "in" {
                        top.phase = CasePhase::InPattern { at_start: true };
                    }
                    *at_cmd_pos = false;
                    return;
                }
                CasePhase::InPattern { .. } => {
                    if w == "esac" {
                        case_states.pop();
                        *at_cmd_pos = false;
                        return;
                    }
                    top.phase = CasePhase::InPattern { at_start: false };
                    *at_cmd_pos = false;
                    return;
                }
                CasePhase::InBody => {
                    if *at_cmd_pos && w == "esac" {
                        case_states.pop();
                        *at_cmd_pos = false;
                        return;
                    }
                }
            }
        }
        if *at_cmd_pos && w == "case" {
            case_states.push(CaseState {
                base_depth: sub_depth,
                phase: CasePhase::ExpectIn,
            });
            *at_cmd_pos = false;
            return;
        }
        *at_cmd_pos = matches!(w.as_str(), "then" | "do" | "else" | "elif" | "{" | "!");
    };

    while i < chars.len() && sub_depth > 0 {
        let c = chars[i];
        if sub_single {
            if c == '\'' {
                sub_single = false;
            }
            i += 1;
            continue;
        }
        if sub_ansi_single {
            if c == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if c == '\'' {
                sub_ansi_single = false;
            }
            i += 1;
            continue;
        }
        if sub_backtick {
            if c == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if c == '`' {
                sub_backtick = false;
            }
            i += 1;
            continue;
        }
        if sub_double {
            if c == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if c == '$' && chars.get(i + 1) == Some(&'(') {
                let end = scan_command_subst_end(chars, i + 2)?;
                i = end + 1;
                continue;
            }
            if c == '`' {
                i += 1;
                while i < chars.len() && chars[i] != '`' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    i += 1;
                }
                if i >= chars.len() {
                    return None;
                }
                i += 1;
                continue;
            }
            if c == '"' {
                sub_double = false;
            }
            i += 1;
            continue;
        }

        if c == '\\' && i + 1 < chars.len() {
            current_word.push(chars[i + 1]);
            if let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && matches!(top.phase, CasePhase::InPattern { .. })
            {
                top.phase = CasePhase::InPattern { at_start: false };
            }
            i += 2;
            continue;
        }
        if c == '$' && chars.get(i + 1) == Some(&'\'') {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            if let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && matches!(top.phase, CasePhase::InPattern { .. })
            {
                top.phase = CasePhase::InPattern { at_start: false };
            }
            sub_ansi_single = true;
            i += 2;
            continue;
        }
        if c == '\'' {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            if let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && matches!(top.phase, CasePhase::InPattern { .. })
            {
                top.phase = CasePhase::InPattern { at_start: false };
            }
            sub_single = true;
            i += 1;
            continue;
        }
        if c == '"' {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            if let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && matches!(top.phase, CasePhase::InPattern { .. })
            {
                top.phase = CasePhase::InPattern { at_start: false };
            }
            sub_double = true;
            i += 1;
            continue;
        }
        if c == '`' {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            sub_backtick = true;
            i += 1;
            continue;
        }
        if c == '#'
            && current_word.is_empty()
            && (i == start
                || chars[i - 1].is_whitespace()
                || matches!(chars[i - 1], ';' | '&' | '|' | '(' | ')' | '{' | '}'))
        {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            at_cmd_pos = true;
            continue;
        }
        if c == '(' {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            if let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && let CasePhase::InPattern { at_start: true } = top.phase
            {
                top.phase = CasePhase::InPattern { at_start: false };
                i += 1;
                continue;
            }
            sub_depth += 1;
            at_cmd_pos = true;
            i += 1;
            continue;
        }
        if c == ')' {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            if let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && matches!(top.phase, CasePhase::InPattern { .. })
            {
                top.phase = CasePhase::InBody;
                at_cmd_pos = true;
                i += 1;
                continue;
            }
            sub_depth -= 1;
            if sub_depth == 0 {
                return Some(i);
            }
            at_cmd_pos = false;
            i += 1;
            continue;
        }
        if c == ';' {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            let is_case_sep = matches!(chars.get(i + 1), Some(&';') | Some(&'&'));
            if is_case_sep
                && let Some(top) = case_states.last_mut()
                && top.base_depth == sub_depth
                && top.phase == CasePhase::InBody
            {
                top.phase = CasePhase::InPattern { at_start: true };
                at_cmd_pos = true;
                if chars.get(i + 1) == Some(&';') && chars.get(i + 2) == Some(&'&') {
                    i += 3;
                } else {
                    i += 2;
                }
                continue;
            }
            at_cmd_pos = true;
            i += 1;
            continue;
        }
        if c.is_whitespace() || matches!(c, '|' | '&' | '{' | '}') {
            flush_word(
                &mut current_word,
                sub_depth,
                &mut at_cmd_pos,
                &mut case_states,
            );
            if matches!(c, '\n' | '\r' | '|' | '&' | '{') {
                at_cmd_pos = true;
            }
            i += 1;
            continue;
        }
        if let Some(top) = case_states.last_mut()
            && top.base_depth == sub_depth
            && matches!(top.phase, CasePhase::InPattern { .. })
        {
            top.phase = CasePhase::InPattern { at_start: false };
        }
        current_word.push(c);
        i += 1;
    }
    None
}

fn unescape_backtick_body(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && matches!(chars[i + 1], '`' | '$' | '\\') {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn extract_substitutions_only(text: &str, nested: &mut Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            i += 2;
            continue;
        }
        if chars[i] == '$' && chars.get(i + 1) == Some(&'(') {
            i += 2;
            let start = i;
            if let Some(end) = scan_command_subst_end(&chars, start) {
                nested.push(chars[start..end].iter().collect());
                i = end + 1;
            } else {
                break;
            }
            continue;
        }
        if chars[i] == '`' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '`' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                i += 1;
            }
            if i < chars.len() {
                let raw: String = chars[start..i].iter().collect();
                nested.push(unescape_backtick_body(&raw));
            }
            i += 1;
            continue;
        }
        i += 1;
    }
}

struct PendingHeredoc {
    delim: String,
    strip_tabs: bool,
    quoted: bool,
    pipeline_id: usize,
}

fn decode_echo_c_escapes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => {
                    out.push('\n');
                    i += 2;
                    continue;
                }
                'r' => {
                    out.push('\r');
                    i += 2;
                    continue;
                }
                't' => {
                    out.push('\t');
                    i += 2;
                    continue;
                }
                '\\' => {
                    out.push('\\');
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn pipeline_piped_args_from_segment(tokens: &[String]) -> Vec<String> {
    let Some((_, exec, args)) = unwrap_command_tokens_inner(tokens, false) else {
        return Vec::new();
    };
    if exec == "echo" {
        let mut idx = 0usize;
        let mut decode_escapes = false;
        while idx < args.len()
            && args[idx].starts_with('-')
            && args[idx].len() >= 2
            && args[idx][1..].chars().all(|c| matches!(c, 'n' | 'e' | 'E'))
        {
            if args[idx][1..].contains('e') {
                decode_escapes = true;
            } else if args[idx][1..].contains('E') {
                decode_escapes = false;
            }
            idx += 1;
        }
        return args[idx..]
            .iter()
            .map(|a| {
                if decode_escapes {
                    decode_echo_c_escapes(a)
                } else {
                    a.clone()
                }
            })
            .collect();
    }
    if exec == "printf" {
        let mut idx = 0usize;
        while idx < args.len() && args[idx].starts_with('-') {
            if args[idx] == "-v" && idx + 1 < args.len() {
                idx += 2;
            } else {
                idx += 1;
            }
        }
        if args.len() > idx + 1 && args[idx].contains('%') {
            idx += 1;
        }
        return args[idx..]
            .iter()
            .map(|a| decode_echo_c_escapes(a))
            .collect();
    }
    args.to_vec()
}

fn extract_find_exec_commands(tokens: &[String]) -> Vec<Vec<String>> {
    let Some((_, exec, args)) = unwrap_command_tokens(tokens) else {
        return Vec::new();
    };
    if exec != "find" {
        return Vec::new();
    }
    let mut cmds = Vec::new();
    let mut idx = 0usize;
    while idx < args.len() {
        if matches!(args[idx].as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
            let start = idx + 1;
            let mut end = start;
            while end < args.len() && !matches!(args[end].as_str(), ";" | "+") {
                end += 1;
            }
            if end > start {
                cmds.push(args[start..end].to_vec());
            }
            idx = end + 1;
        } else {
            idx += 1;
        }
    }
    cmds
}

fn xargs_cmd_expects_single_script_arg(cmd_tail: &[String]) -> bool {
    let Some((_, exec, args)) = unwrap_command_tokens(cmd_tail) else {
        return false;
    };
    let trimmed = if args.last().is_some_and(|a| a == "--") {
        &args[..args.len() - 1]
    } else {
        args
    };
    let Some(last) = trimmed.last().map(String::as_str) else {
        return false;
    };
    if matches!(
        exec.as_str(),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish"
    ) {
        return matches!(last, "-c" | "-lc" | "-xc" | "-ec")
            || (last.starts_with('-') && !last.starts_with("--") && last.contains('c'));
    }
    if exec == "py" || exec.starts_with("python") {
        return last == "-c"
            || (last.starts_with('-') && !last.starts_with("--") && last.contains('c'));
    }
    if matches!(exec.as_str(), "node" | "nodejs" | "bun") {
        return matches!(last, "-e" | "-p" | "-pe" | "-ep" | "--eval" | "--print");
    }
    if matches!(exec.as_str(), "perl" | "ruby") {
        return matches!(last, "-e" | "-E" | "-pe" | "-ne");
    }
    exec == "php" && last == "-r"
}

fn xargs_options_from_segment(tokens: &[String]) -> (usize, Option<String>, bool) {
    let Some((xargs_idx, _, args)) = unwrap_command_tokens_inner(tokens, false) else {
        return (0, None, true);
    };
    let mut replace_marker: Option<String> = None;
    let mut split_whitespace = true;
    let mut idx = 0usize;
    while idx < args.len() && args[idx].starts_with('-') {
        let flag = args[idx].as_str();
        idx += 1;
        if flag == "--" {
            break;
        }
        if matches!(flag, "-0" | "--null")
            || flag == "-d"
            || flag.starts_with("-d")
            || flag.starts_with("--delimiter")
        {
            split_whitespace = false;
        }
        if matches!(flag, "-I" | "--replace") && idx < args.len() {
            replace_marker = Some(args[idx].clone());
            idx += 1;
            continue;
        }
        if let Some(m) = flag.strip_prefix("-I").filter(|m| !m.is_empty()) {
            replace_marker = Some(m.to_owned());
            continue;
        }
        if let Some(m) = flag.strip_prefix("--replace=") {
            replace_marker = Some(if m.is_empty() {
                "{}".to_owned()
            } else {
                m.to_owned()
            });
            continue;
        }
        if flag == "-i" || flag == "--replace" {
            replace_marker = Some("{}".to_owned());
            continue;
        }
        if let Some(m) = flag.strip_prefix("-i").filter(|m| !m.is_empty()) {
            replace_marker = Some(m.to_owned());
            continue;
        }
        if xargs_flag_takes_value(flag) && idx < args.len() {
            idx += 1;
        }
    }
    (xargs_idx + 1 + idx, replace_marker, split_whitespace)
}

fn strip_trailing_fd_number(current: &mut String) {
    // `rfind`/`find` return byte offsets; advancing by one byte inside a multi-byte character
    // panics on the slice below (found by `hook_pre_tool` fuzzing).
    let digit_start = current
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_ascii_digit())
        .map_or(0, |(idx, c)| idx + c.len_utf8());
    if digit_start < current.len() {
        let before = &current[..digit_start];
        if before.is_empty()
            || before.chars().last().is_some_and(|c| {
                c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '{' | '}')
            })
        {
            current.truncate(digit_start);
        }
    }
}

fn extract_all_shell_segments(command: &str) -> std::result::Result<ParsedShell, ()> {
    let mut segments = Vec::new();
    let mut pipeline_counter = 0usize;
    extract_shell_segments_depth(command, 0, &mut pipeline_counter, &mut segments)?;
    let mut xargs_scanned_until = 0usize;
    let mut find_scanned_until = 0usize;
    for _pass in 0..4 {
        let mut xargs_updates: Vec<(usize, usize, Option<String>, Vec<String>)> = Vec::new();
        for idx in xargs_scanned_until..segments.len() {
            let seg = &segments[idx];
            if !seg.tokens.is_empty() && segment_uses_xargs(&seg.tokens) {
                let (cmd_start, replace_marker, split_ws) = xargs_options_from_segment(&seg.tokens);
                let mut piped = Vec::new();
                for prev in &segments[..idx] {
                    if prev.pipeline_id == seg.pipeline_id {
                        piped.extend(pipeline_piped_args_from_segment(&prev.tokens));
                    }
                }
                if !piped.is_empty() {
                    let cmd_tail = &seg.tokens[cmd_start..];
                    let expects_script_arg = xargs_cmd_expects_single_script_arg(cmd_tail);
                    let effective_piped = if expects_script_arg {
                        vec![piped.join(" ")]
                    } else if replace_marker.is_some() || !split_ws {
                        piped
                    } else {
                        let mut words = Vec::new();
                        for raw_arg in piped {
                            match shell_words::split(&raw_arg) {
                                Ok(parts) if !parts.is_empty() => words.extend(parts),
                                _ => words.extend(raw_arg.split_whitespace().map(str::to_owned)),
                            }
                        }
                        words
                    };
                    if !effective_piped.is_empty() {
                        xargs_updates.push((idx, cmd_start, replace_marker, effective_piped));
                    }
                }
            }
        }
        xargs_scanned_until = segments.len();

        let mut extra_nested: Vec<String> = Vec::new();
        for (idx, cmd_start, replace_marker, piped) in xargs_updates {
            if let Some(marker) = replace_marker {
                let replacement = piped.join(" ");
                for tok in &mut segments[idx].tokens[cmd_start..] {
                    if tok.contains(&marker) {
                        *tok = tok.replace(&marker, &replacement);
                    }
                }
            } else {
                segments[idx].tokens.extend(piped);
            }
            if let Some(inner) = subshell_inner_command(&segments[idx].tokens) {
                extra_nested.push(inner);
            }
        }

        let find_extracted: Vec<(usize, Vec<String>)> = segments[find_scanned_until..]
            .iter()
            .flat_map(|seg| {
                extract_find_exec_commands(&seg.tokens)
                    .into_iter()
                    .map(move |cmd_tokens| (seg.pipeline_id, cmd_tokens))
            })
            .collect();
        find_scanned_until = segments.len();

        let had_work = !find_extracted.is_empty() || !extra_nested.is_empty();
        for (pipeline_id, cmd_tokens) in find_extracted {
            if let Some(inner) = subshell_inner_command(&cmd_tokens) {
                extra_nested.push(inner);
            }
            segments.push(ShellSegment {
                tokens: cmd_tokens,
                has_redirect_write: false,
                pipeline_id,
            });
        }
        for inner in extra_nested {
            extract_shell_segments_depth(&inner, 1, &mut pipeline_counter, &mut segments)?;
        }
        if !had_work {
            break;
        }
    }
    let mut mutating_pipelines = std::collections::BTreeSet::new();
    for seg in &segments {
        if !seg.tokens.is_empty()
            && segment_uses_xargs(&seg.tokens)
            && segment_mutates_files(&seg.tokens)
        {
            mutating_pipelines.insert(seg.pipeline_id);
        }
    }
    Ok(ParsedShell {
        segments,
        mutating_pipelines,
    })
}

fn extract_shell_segments_depth(
    command: &str,
    depth: usize,
    pipeline_counter: &mut usize,
    out: &mut Vec<ShellSegment>,
) -> std::result::Result<(), ()> {
    let chars: Vec<char> = command.chars().collect();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut current = String::new();
    let mut has_redirect = false;
    let mut raw_segments: Vec<(String, usize, bool)> = Vec::new();
    let mut nested_commands: Vec<String> = Vec::new();
    let mut pending_heredocs: std::collections::VecDeque<PendingHeredoc> =
        std::collections::VecDeque::new();
    let mut pending_herestrings: Vec<(usize, String, bool)> = Vec::new();
    let mut group_starts: Vec<(usize, usize, bool)> = Vec::new();
    let mut last_sep_was_single_pipe = false;

    let flush =
        |cur: &mut String, redir: &mut bool, pid: usize, dst: &mut Vec<(String, usize, bool)>| {
            if !cur.trim().is_empty() {
                dst.push((std::mem::take(cur), pid, *redir));
            } else {
                cur.clear();
            }
            *redir = false;
        };

    while i < chars.len() {
        let ch = chars[i];
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            current.push(ch);
            i += 1;
            continue;
        }

        // Only turn `\` into `/` inside Windows-rooted/relative path tokens; preserve
        // POSIX backslash escapes (`\"`, `ter\raform`, `.e\nv`) so `shell_words` handles them honestly.
        if ch == '\\' {
            if active_token_looks_like_windows_path(&current, in_double) {
                current.push('/');
                i += 1;
                continue;
            }
            if let Some(next) = chars.get(i + 1).copied() {
                current.push('\\');
                current.push(next);
                i += 2;
                continue;
            }
            current.push('\\');
            i += 1;
            continue;
        }

        if ch == '$' && chars.get(i + 1) == Some(&'(') {
            i += 2;
            let start = i;
            let Some(end) = scan_command_subst_end(&chars, start) else {
                return Err(());
            };
            let inner: String = chars[start..end].iter().collect();
            nested_commands.push(inner);
            last_sep_was_single_pipe = false;
            i = end + 1;
            continue;
        }

        if ch == '`' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '`' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                i += 1;
            }
            if i >= chars.len() {
                return Err(());
            }
            let inner: String = chars[start..i].iter().collect();
            nested_commands.push(unescape_backtick_body(&inner));
            last_sep_was_single_pipe = false;
            i += 1;
            continue;
        }

        if ch == '$' && chars.get(i + 1) == Some(&'\'') && !in_double {
            let Some((decoded, next_i)) = decode_ansi_c_single_quote(&chars, i + 2) else {
                return Err(());
            };
            current.push_str(&encode_posix_single_quoted(&decoded));
            last_sep_was_single_pipe = false;
            i = next_i;
            continue;
        }

        if ch == '\'' && !in_double {
            in_single = true;
            last_sep_was_single_pipe = false;
            current.push(ch);
            i += 1;
            continue;
        }
        if ch == '"' {
            in_double = !in_double;
            last_sep_was_single_pipe = false;
            current.push(ch);
            i += 1;
            continue;
        }

        if !in_double {
            if ch == '#'
                && (i == 0
                    || chars[i - 1].is_whitespace()
                    || matches!(chars[i - 1], ';' | '&' | '|' | '(' | ')' | '{' | '}'))
            {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            let is_brace_group_delim = matches!(ch, '{' | '}')
                && (i == 0
                    || chars[i - 1].is_whitespace()
                    || matches!(chars[i - 1], ';' | '&' | '|' | '(' | ')'))
                && (i + 1 >= chars.len()
                    || chars[i + 1].is_whitespace()
                    || matches!(chars[i + 1], ';' | '&' | '|' | '(' | ')'));
            if matches!(ch, ';' | '\n' | '\r' | '(' | ')') || is_brace_group_delim {
                flush(
                    &mut current,
                    &mut has_redirect,
                    *pipeline_counter,
                    &mut raw_segments,
                );
                if ch == '(' || (is_brace_group_delim && ch == '{') {
                    let entered_via_pipe = last_sep_was_single_pipe;
                    last_sep_was_single_pipe = false;
                    group_starts.push((raw_segments.len(), *pipeline_counter, entered_via_pipe));
                    if !entered_via_pipe {
                        *pipeline_counter += 1;
                    }
                } else if ch == ')' || (is_brace_group_delim && ch == '}') {
                    last_sep_was_single_pipe = false;
                    let mut look = i + 1;
                    while look < chars.len() && matches!(chars[look], ' ' | '\t') {
                        look += 1;
                    }
                    let followed_by_single_pipe =
                        chars.get(look) == Some(&'|') && chars.get(look + 1) != Some(&'|');
                    if let Some((seg_start, group_pid, entered_via_pipe)) = group_starts.pop() {
                        if followed_by_single_pipe || entered_via_pipe {
                            for seg in &mut raw_segments[seg_start..] {
                                seg.1 = group_pid;
                            }
                            *pipeline_counter = group_pid;
                        } else {
                            *pipeline_counter += 1;
                        }
                    } else {
                        *pipeline_counter += 1;
                    }
                } else {
                    last_sep_was_single_pipe = false;
                    *pipeline_counter += 1;
                }
                i += 1;
                if ch == '\n' {
                    while let Some(hd) = pending_heredocs.pop_front() {
                        let mut body_lines = Vec::new();
                        while i < chars.len() {
                            let line_start = i;
                            while i < chars.len() && chars[i] != '\n' {
                                i += 1;
                            }
                            let line_text: String = chars[line_start..i].iter().collect();
                            if i < chars.len() && chars[i] == '\n' {
                                i += 1;
                            }
                            let raw_cmp = line_text.trim_end_matches('\r');
                            let cmp = if hd.strip_tabs {
                                raw_cmp.trim_start_matches('\t')
                            } else {
                                raw_cmp
                            };
                            if cmp == hd.delim {
                                break;
                            }
                            body_lines.push(line_text);
                        }
                        if !body_lines.is_empty() {
                            route_stdin_payload_for_pipeline(
                                body_lines.join("\n"),
                                hd.quoted,
                                hd.pipeline_id,
                                &raw_segments,
                                &mut nested_commands,
                                out,
                            );
                        }
                    }
                }
                continue;
            }
            if ch == '&' {
                if chars.get(i + 1) == Some(&'>') {
                    last_sep_was_single_pipe = false;
                    has_redirect = true;
                    strip_trailing_fd_number(&mut current);
                    current.push_str(" &> ");
                    i += 2;
                    continue;
                }
                flush(
                    &mut current,
                    &mut has_redirect,
                    *pipeline_counter,
                    &mut raw_segments,
                );
                last_sep_was_single_pipe = false;
                *pipeline_counter += 1;
                if chars.get(i + 1) == Some(&'&') {
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if ch == '|' {
                flush(
                    &mut current,
                    &mut has_redirect,
                    *pipeline_counter,
                    &mut raw_segments,
                );
                if chars.get(i + 1) == Some(&'|') {
                    last_sep_was_single_pipe = false;
                    *pipeline_counter += 1;
                    i += 2;
                } else {
                    last_sep_was_single_pipe = true;
                    i += 1;
                }
                continue;
            }
            if ch == '>' {
                last_sep_was_single_pipe = false;
                strip_trailing_fd_number(&mut current);
                if chars.get(i + 1) == Some(&'>') {
                    has_redirect = true;
                    current.push_str(" >> ");
                    i += 2;
                } else if chars.get(i + 1) == Some(&'&') {
                    has_redirect = true;
                    current.push_str(" >&");
                    i += 2;
                } else if chars.get(i + 1) == Some(&'|') {
                    has_redirect = true;
                    current.push_str(" >| ");
                    i += 2;
                } else {
                    has_redirect = true;
                    current.push_str(" > ");
                    i += 1;
                }
                continue;
            }
            if ch == '<' {
                last_sep_was_single_pipe = false;
                strip_trailing_fd_number(&mut current);
                if chars.get(i + 1) == Some(&'<') {
                    if chars.get(i + 2) == Some(&'<') {
                        current.push(' ');
                        if let Some((word, next_i, single_quoted)) =
                            scan_shell_word_for_herestring(&chars, i + 3)?
                        {
                            pending_herestrings.push((*pipeline_counter, word, single_quoted));
                            i = next_i;
                        } else {
                            i += 3;
                        }
                    } else {
                        current.push(' ');
                        let mut k = i + 2;
                        let strip_tabs = chars.get(k) == Some(&'-');
                        if strip_tabs {
                            k += 1;
                        }
                        while k < chars.len() && matches!(chars[k], ' ' | '\t') {
                            k += 1;
                        }
                        let mut delim = String::new();
                        let mut quoted = false;
                        while k < chars.len()
                            && !chars[k].is_whitespace()
                            && !matches!(chars[k], ';' | '|' | '&' | '(' | ')' | '{' | '}')
                        {
                            if matches!(chars[k], '\'' | '"') {
                                quoted = true;
                                k += 1;
                            } else if chars[k] == '\\' && k + 1 < chars.len() {
                                quoted = true;
                                delim.push(chars[k + 1]);
                                k += 2;
                            } else {
                                delim.push(chars[k]);
                                k += 1;
                            }
                        }
                        if !delim.is_empty() {
                            pending_heredocs.push_back(PendingHeredoc {
                                delim,
                                strip_tabs,
                                quoted,
                                pipeline_id: *pipeline_counter,
                            });
                            i = k;
                        } else {
                            i += 2;
                        }
                    }
                } else if chars.get(i + 1) == Some(&'&') {
                    current.push_str(" <&");
                    i += 2;
                } else {
                    current.push_str(" < ");
                    i += 1;
                }
                continue;
            }
        }

        if !ch.is_whitespace() {
            last_sep_was_single_pipe = false;
        }
        current.push(ch);
        i += 1;
    }

    if in_single || in_double {
        return Err(());
    }
    flush(
        &mut current,
        &mut has_redirect,
        *pipeline_counter,
        &mut raw_segments,
    );
    *pipeline_counter += 1;

    for (pid, word, single_quoted) in pending_herestrings {
        route_stdin_payload_for_pipeline(
            word,
            single_quoted,
            pid,
            &raw_segments,
            &mut nested_commands,
            out,
        );
    }

    for (raw, pid, redir) in raw_segments {
        let mut tokens = shell_words::split(&raw).map_err(|_| ())?;
        if tokens.is_empty() {
            continue;
        }
        if let Some(inner) = subshell_inner_command(&tokens) {
            nested_commands.push(inner);
        }
        // Preserve raw Windows backslash path forms (e.g. `cat infra\prod\main.tf`) alongside
        // POSIX-unescaped tokens without breaking POSIX `ter\raform` / `.e\nv` unescaping.
        for word in raw.split_whitespace() {
            let trimmed = word.trim_matches(|c| matches!(c, '"' | '\''));
            if trimmed.contains('\\') {
                let win_slash = trimmed.replace('\\', "/");
                if !tokens.contains(&win_slash) {
                    tokens.push(win_slash);
                }
            }
        }
        out.push(ShellSegment {
            tokens,
            has_redirect_write: redir,
            pipeline_id: pid,
        });
    }

    if !nested_commands.is_empty() {
        if depth >= 4 {
            return Err(());
        }
        for sub in nested_commands {
            extract_shell_segments_depth(&sub, depth + 1, pipeline_counter, out)?;
        }
    }
    Ok(())
}

fn base_subcommand_after_global_flags(args: &[String]) -> Option<(&str, &[String])> {
    let mut idx = 0usize;
    while idx < args.len() {
        let arg = args[idx].as_str();
        if arg == "--" {
            idx += 1;
            break;
        }
        if !arg.starts_with('-') {
            return Some((arg, &args[idx + 1..]));
        }
        idx += 1;
        if !arg.contains('=') && matches!(arg, "-C" | "--directory" | "--color") && idx < args.len()
        {
            idx += 1;
        }
    }
    args.get(idx).map(|sub| (sub.as_str(), &args[idx + 1..]))
}

fn segment_invokes_human_gate_cli_direct(seg_tokens: &[String]) -> bool {
    if let Some((_, exec, args)) = unwrap_command_tokens(seg_tokens) {
        if exec == "base"
            && let Some((sub, rest)) = base_subcommand_after_global_flags(args)
        {
            if sub == "approve" {
                return true;
            }
            if sub == "work"
                && let Some((sub2, _)) = base_subcommand_after_global_flags(rest)
                && sub2 == "move"
                && rest
                    .iter()
                    .any(|t| t == "--verdict" || t.starts_with("--verdict="))
            {
                return true;
            }
        }
        if let Some((_, script)) = collect_interpreter_script_tokens(seg_tokens) {
            let tokens = extract_quoted_and_path_tokens(&script);
            let has_base = tokens.iter().any(|t| normalized_exec_name(t) == "base");
            let has_approve = tokens.iter().any(|t| t == "approve");
            let has_work_verdict = tokens.iter().any(|t| t == "work")
                && tokens
                    .iter()
                    .any(|t| t == "--verdict" || t.starts_with("--verdict="));
            if has_base && (has_approve || has_work_verdict) {
                return true;
            }
        }
    }
    // Catch `$(which base) approve ...`, `$b approve ...`, `base appr$()ove ...`, backticks in command pos
    let has_cmd_subst = seg_tokens.iter().any(|tok| {
        tok.contains("$(") || tok.contains('`') || (tok.starts_with('$') && tok.len() > 1)
    });
    if has_cmd_subst {
        let mentions_approve = seg_tokens.iter().any(|t| {
            t == "approve"
                || t == "--verdict"
                || t.starts_with("--verdict=")
                || (t.contains("approve")
                    && (t.contains("$(") || t.contains('`') || t.contains('$')))
        });
        if mentions_approve {
            return true;
        }
    }
    false
}

fn segment_invokes_human_gate_cli(seg_tokens: &[String]) -> bool {
    segment_invokes_human_gate_cli_direct(seg_tokens)
        || interpreter_script_matches(seg_tokens, segment_invokes_human_gate_cli_direct)
}

fn invokes_base_approve(command: &str) -> bool {
    match extract_all_shell_segments(command) {
        Ok(parsed) => {
            if parsed
                .segments
                .iter()
                .any(|seg| segment_invokes_human_gate_cli(&seg.tokens))
            {
                return true;
            }
            if command.contains("$(") || command.contains('`') {
                let starts_approve = parsed.segments.iter().any(|seg| {
                    seg.tokens.first().is_some_and(|tok| {
                        tok == "approve" || tok == "--verdict" || tok.starts_with("--verdict=")
                    })
                });
                let split_base_approve = parsed.segments.iter().any(|seg| {
                    seg.tokens
                        .iter()
                        .any(|tok| normalized_exec_name(tok) == "base")
                }) && parsed.segments.iter().any(|seg| {
                    seg.tokens.iter().any(|tok| {
                        tok == "approve" || tok == "--verdict" || tok.starts_with("--verdict=")
                    })
                });
                return starts_approve || split_base_approve;
            }
            false
        }
        Err(()) => {
            let words = split_raw_words_with_redirects(command);
            let lower_words: Vec<String> = words.iter().map(|w| normalized_exec_name(w)).collect();
            (lower_words.contains(&"base".to_owned()) || command.contains("$("))
                && words
                    .iter()
                    .any(|w| w == "approve" || w == "--verdict" || w.starts_with("--verdict="))
        }
    }
}

fn pushes_default_branch(
    command: &str,
    default_branch: &str,
    current_branch: Option<&str>,
) -> bool {
    match extract_all_shell_segments(command) {
        Ok(parsed) => parsed
            .segments
            .iter()
            .any(|seg| command_pushes_default_branch(&seg.tokens, default_branch, current_branch)),
        Err(()) => {
            let mut words = split_raw_words_with_redirects(command);
            let mut extra_ref_parts = Vec::new();
            for word in &words {
                let stripped = word.trim_start_matches('+');
                if stripped.contains(':') {
                    for part in stripped.split(':').filter(|p| !p.is_empty()) {
                        extra_ref_parts.push(part.to_owned());
                    }
                }
            }
            words.extend(extra_ref_parts);
            words.iter().any(|w| normalized_exec_name(w) == "git")
                && words.iter().any(|w| w == "push" || w == "send-pack")
                && words.iter().any(|word| {
                    word == default_branch
                        || word.ends_with(&format!("/{default_branch}"))
                        || word == "HEAD"
                        || word == "@"
                        || word == "--all"
                        || word == "--mirror"
                })
        }
    }
}

fn refspec_targets_default_branch(
    raw_refspec: &str,
    default_branch: &str,
    current_branch: Option<&str>,
) -> bool {
    let refspec = raw_refspec.trim_start_matches('+');
    if refspec == ":" || refspec.contains('*') || refspec.contains('$') {
        return true;
    }
    if ((refspec == "HEAD" || refspec == "@") && current_branch == Some(default_branch))
        || refspec == default_branch
        || refspec.ends_with(&format!(":{default_branch}"))
        || refspec.ends_with(&format!("/{default_branch}"))
    {
        return true;
    }
    false
}

fn command_pushes_default_branch(
    tokens: &[String],
    default_branch: &str,
    current_branch: Option<&str>,
) -> bool {
    command_pushes_default_branch_direct(tokens, default_branch, current_branch)
        || interpreter_script_matches(tokens, |sub_tokens| {
            command_pushes_default_branch_direct(sub_tokens, default_branch, current_branch)
        })
}

fn command_pushes_default_branch_direct(
    tokens: &[String],
    default_branch: &str,
    current_branch: Option<&str>,
) -> bool {
    let Some((_, exec, rest)) = unwrap_command_tokens(tokens) else {
        return false;
    };
    if exec != "git" {
        return false;
    }
    let git = parse_git_invocation(rest);
    let mut has_risky_git_config = false;
    let mut push_aliases: Vec<String> = Vec::new();
    let mut env_aliases: Vec<String> = Vec::new();
    for (cfg_kv, is_config_env) in &git.config_kvs {
        let lower = cfg_kv.to_ascii_lowercase();
        if let Some(after_alias) = lower.strip_prefix("alias.") {
            has_risky_git_config = true;
            if let Some((alias_name, alias_val)) = after_alias.split_once('=') {
                let name = alias_name.trim().to_owned();
                if *is_config_env {
                    env_aliases.push(name);
                } else {
                    let unescaped = alias_val.replace('\\', "");
                    let is_bang = alias_val.trim_start().starts_with('!');
                    if alias_val.contains("push")
                        || alias_val.contains("send-pack")
                        || unescaped.contains("push")
                        || unescaped.contains("send-pack")
                        || (is_bang
                            && (alias_val.contains('$')
                                || alias_val.contains('`')
                                || unescaped.contains("eval")))
                    {
                        push_aliases.push(name);
                    }
                }
            } else if !after_alias.trim().is_empty() {
                push_aliases.push(after_alias.trim().to_owned());
            }
        } else if lower.starts_with("push.") || lower.starts_with("remote.") {
            has_risky_git_config = true;
        }
    }
    if !push_aliases.is_empty() {
        return true;
    }
    if let Some(subcmd) = git.subcmd
        && env_aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(subcmd))
    {
        return true;
    }
    if has_risky_git_config
        && rest
            .iter()
            .any(|t| t == default_branch || t.contains(default_branch) || t.contains("push"))
    {
        return true;
    }
    let Some(subcmd) = git.subcmd else {
        return false;
    };
    if !matches!(subcmd, "push" | "send-pack") {
        return false;
    }
    if has_risky_git_config {
        return true;
    }
    let arguments = &rest[git.subcmd_idx + 1..];
    let mut non_flags: Vec<&str> = Vec::new();
    let mut arg_idx = 0usize;
    while arg_idx < arguments.len() {
        let tok = arguments[arg_idx].as_str();
        if tok == "--" {
            non_flags.extend(arguments[arg_idx + 1..].iter().map(String::as_str));
            break;
        }
        if tok.starts_with('-') {
            arg_idx += 1;
            if !tok.contains('=')
                && matches!(
                    tok,
                    "-o" | "--push-option" | "--repo" | "--receive-pack" | "--exec"
                )
                && arg_idx < arguments.len()
            {
                arg_idx += 1;
            }
            continue;
        }
        non_flags.push(tok);
        arg_idx += 1;
    }

    if non_flags.len() < 2 {
        if arguments
            .iter()
            .any(|argument| matches!(argument.as_str(), "--all" | "--mirror"))
        {
            return true;
        }
        if non_flags
            .iter()
            .any(|refspec| refspec_targets_default_branch(refspec, default_branch, current_branch))
        {
            return true;
        }
        return current_branch.is_none_or(|branch| branch == default_branch);
    }
    non_flags[1..]
        .iter()
        .any(|refspec| refspec_targets_default_branch(refspec, default_branch, current_branch))
}

fn current_branch(project_root: &Path) -> Option<String> {
    Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["symbolic-ref", "--quiet", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|branch| !branch.is_empty())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn pending_request_denies_until_answered() {
        let project = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".base")).unwrap();
        Config::default().save(project.path()).unwrap();
        let run = project.path().join(".base/runs/2026-07-15-demo/approvals");
        fs::create_dir_all(&run).unwrap();
        assert!(pending_gate_reason(project.path()).is_none());
        let req_bytes = b"what needs approval";
        let req_sha = crate::integrity::digest(req_bytes);
        fs::write(run.join("plan-approval.md.request"), req_bytes).unwrap();
        let reason = pending_gate_reason(project.path()).expect("pending gate denies");
        assert!(reason.contains("2026-07-15-demo plan-approval"), "{reason}");
        assert!(reason.contains("base approve"), "{reason}");

        // Bare verdict without matching request-sha256 remains denied
        fs::write(
            run.join("plan-approval.md"),
            "# Gate decision: approved\n\n- verdict: approved\n",
        )
        .unwrap();
        assert!(pending_gate_reason(project.path()).is_some());

        // Matching request-sha256 + approved satisfies gate
        fs::write(
            run.join("plan-approval.md"),
            format!(
                "# Gate decision: approved\n\n- verdict: approved\n- request-sha256: {req_sha}\n"
            ),
        )
        .unwrap();
        assert!(pending_gate_reason(project.path()).is_none());

        // Explicit denial keeps mutating tools denied
        fs::remove_file(run.join("plan-approval.md")).unwrap();
        fs::write(
            run.join("plan-approval.md"),
            format!("# Gate decision: denied\n\n- verdict: denied\n- request-sha256: {req_sha}\n"),
        )
        .unwrap();
        assert!(pending_gate_reason(project.path()).is_some());
    }

    #[test]
    fn projects_without_runs_do_not_scan() {
        let project = tempfile::TempDir::new().unwrap();
        assert!(pending_gate_reason(project.path()).is_none());
    }

    #[test]
    fn unrelated_or_removed_request_files_do_not_gate_mutation() {
        let project = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".base")).unwrap();
        Config::default().save(project.path()).unwrap();
        let run = project.path().join(".base/runs/demo");
        fs::create_dir_all(run.join("evidence")).unwrap();
        fs::create_dir_all(run.join("approvals")).unwrap();
        fs::write(run.join("evidence/verifier.request"), "fixture").unwrap();
        fs::write(run.join("approvals/removed-gate.md.request"), "stale").unwrap();
        assert!(pending_gate_reason(project.path()).is_none());
    }

    #[test]
    fn custom_approval_paths_still_report_the_configured_gate_id() {
        let project = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".base")).unwrap();
        let mut config = Config::default();
        config.gates[0].id = "security-review".to_owned();
        config.gates[0].satisfied_by = Some("approvals/human-verdict.md".to_owned());
        config.save(project.path()).unwrap();
        let run = project.path().join(".base/runs/demo/approvals");
        fs::create_dir_all(&run).unwrap();
        fs::write(run.join("human-verdict.md.request"), "pending").unwrap();

        let reason = pending_gate_reason(project.path()).unwrap();
        assert!(
            reason.contains("base approve demo security-review"),
            "{reason}"
        );
        assert!(
            !reason.contains("base approve demo human-verdict"),
            "{reason}"
        );
    }

    #[test]
    fn agent_tools_cannot_create_or_rewrite_human_verdict_artifacts() {
        let project = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".base")).unwrap();
        Config::default().save(project.path()).unwrap();
        let verdict = project
            .path()
            .join(".base/runs/demo/approvals/plan-approval.md")
            .display()
            .to_string();
        let write = json!({
            "tool_name": "Write",
            "tool_input": {"file_path": verdict, "content": "- verdict: approved"}
        });
        assert!(approval_artifact_write_reason(&write, project.path()).is_some());
        let patch = json!({
            "tool_name": "apply_patch",
            "tool_input": {"patch": "*** Begin Patch\n*** Add File: .base/runs/demo/approvals/plan-approval.md\n+- verdict: approved\n*** End Patch"}
        });
        assert!(approval_artifact_write_reason(&patch, project.path()).is_some());
        let copilot_alias = json!({
            "tool_name": "Edit",
            "tool_input": {"patch": "*** Begin Patch\n*** Add File: .base/runs/demo/approvals/plan-approval.md\n+- verdict: approved\n*** End Patch"}
        });
        assert!(approval_artifact_write_reason(&copilot_alias, project.path()).is_some());
        let request = json!({
            "tool_name": "apply_patch",
            "tool_input": {"patch": "*** Begin Patch\n*** Add File: .base/runs/demo/approvals/plan-approval.md.request\n+Please review.\n*** End Patch"}
        });
        assert!(approval_artifact_write_reason(&request, project.path()).is_none());
        let read = json!({
            "tool_name": "Bash",
            "tool_input": {"command": "Get-Content .base/runs/demo/approvals/plan-approval.md"}
        });
        assert!(approval_artifact_write_reason(&read, project.path()).is_none());
        let shell_write = json!({
            "tool_name": "Bash",
            "tool_input": {"command": "Set-Content .base/runs/demo/approvals/plan-approval.md approved"}
        });
        assert!(approval_artifact_write_reason(&shell_write, project.path()).is_some());
        let mcp_read = json!({
            "tool_name": "mcp__github__get_file_contents",
            "tool_input": {"branch": "main", "path": ".base/runs/demo/approvals/plan-approval.md"}
        });
        assert!(approval_artifact_write_reason(&mcp_read, project.path()).is_none());
        let mcp_write = json!({
            "tool_name": "mcp__github__create_or_update_file",
            "tool_input": {"branch": "feature", "path": ".base/runs/demo/approvals/plan-approval.md"}
        });
        assert!(approval_artifact_write_reason(&mcp_write, project.path()).is_some());
    }

    #[test]
    fn catches_explicit_and_implicit_default_pushes() {
        assert!(pushes_default_branch("git push origin main", "main", None));
        assert!(pushes_default_branch(
            "git push origin HEAD:main",
            "main",
            None
        ));
        assert!(pushes_default_branch("git push", "main", None));
        assert!(pushes_default_branch(
            "npm test && git push origin main",
            "main",
            None
        ));
        assert!(pushes_default_branch("git push origin +main", "main", None));
        assert!(pushes_default_branch(
            "git push origin +HEAD:main",
            "main",
            None
        ));
        assert!(pushes_default_branch(
            r#""C:\Program Files\Git\cmd\git.exe" push origin main"#,
            "main",
            None
        ));
        assert!(pushes_default_branch(
            "git push origin HEAD",
            "main",
            Some("main")
        ));
        assert!(!pushes_default_branch(
            "git push origin HEAD",
            "main",
            Some("feature/x")
        ));
        assert!(!pushes_default_branch(
            "git push",
            "main",
            Some("feature/x")
        ));
        assert!(pushes_default_branch(
            "git push --all",
            "main",
            Some("feature/x")
        ));
    }

    #[test]
    fn blocks_agent_invocation_of_the_human_approval_command() {
        assert!(invokes_base_approve("base approve run plan-approval"));
        assert!(invokes_base_approve(
            r#"C:\Users\tester\.cargo\bin\base.exe approve run plan-approval"#
        ));
        assert!(!invokes_base_approve(
            r#"git commit -m "document base approve syntax""#
        ));
    }

    #[test]
    fn denies_github_mcp_writes_to_default_branch() {
        let push = serde_json::json!({
            "tool_name": "mcp__github__push_files",
            "tool_input": {"owner": "o", "repo": "r", "branch": "main", "message": "m"}
        });
        assert!(denial_reason(&push, "main", None).is_some());
        let update = serde_json::json!({
            "tool_name": "mcp__github__create_or_update_file",
            "tool_input": {"branch": "refs/heads/main"}
        });
        assert!(denial_reason(&update, "main", None).is_some());
        let copilot_live_shape = serde_json::json!({
            "tool_name": "github-mcp-server-push_files",
            "tool_input": {"owner": "o", "repo": "r", "branch": "main", "message": "m"}
        });
        assert!(denial_reason(&copilot_live_shape, "main", None).is_some());
        let unrelated_suffix = serde_json::json!({
            "tool_name": "custom-update_file",
            "tool_input": {"branch": "main"}
        });
        assert!(denial_reason(&unrelated_suffix, "main", None).is_none());
    }

    #[test]
    fn permits_github_mcp_review_path() {
        let feature = serde_json::json!({
            "tool_name": "mcp__github__push_files",
            "tool_input": {"branch": "feature/x"}
        });
        assert!(denial_reason(&feature, "main", None).is_none());
        let merge = serde_json::json!({
            "tool_name": "mcp__github__merge_pull_request",
            "tool_input": {"pullNumber": 2}
        });
        assert!(denial_reason(&merge, "main", None).is_none());
    }

    #[test]
    fn permits_github_mcp_reads_from_the_default_branch() {
        let read = serde_json::json!({
            "tool_name": "mcp__github__get_file_contents",
            "tool_input": {"branch": "main", "path": "README.md"}
        });
        assert!(denial_reason(&read, "main", None).is_none());
        let copilot_read = serde_json::json!({
            "tool_name": "github-mcp-server-get_file_contents",
            "tool_input": {"branch": "main", "path": "README.md"}
        });
        assert!(denial_reason(&copilot_read, "main", None).is_none());
    }

    #[test]
    fn permits_explicit_feature_pushes() {
        assert!(!pushes_default_branch(
            "git push origin feature/base",
            "main",
            None
        ));
        assert!(!pushes_default_branch("cargo test", "main", None));
    }

    #[test]
    fn permits_quoted_text_mentioning_pushes() {
        assert!(!pushes_default_branch(
            r#"git commit -m "x; git push remains""#,
            "main",
            None
        ));
        assert!(!pushes_default_branch(
            "git commit -q -m \"$(cat <<'EOF'\nbound only to Bash git push;\nchanges remain the review path\nEOF\n)\" && git push -u origin feat/w-0002-mcp-gate",
            "main",
            None
        ));
    }

    #[test]
    fn catches_no_space_separators() {
        assert!(pushes_default_branch(
            "cd x&&git push origin main",
            "main",
            None
        ));
        assert!(pushes_default_branch("true||git push", "main", None));
    }

    #[test]
    fn unparseable_input_fails_closed_on_words() {
        assert!(pushes_default_branch(
            "git push origin main \"oops",
            "main",
            None
        ));
        assert!(!pushes_default_branch(
            "echo \"unbalanced git push remains",
            "main",
            None
        ));
    }

    #[test]
    fn gemini_and_antigravity_payloads_enforce_default_branch_and_artifact_guards() {
        let project = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".base")).unwrap();
        Config::default().save(project.path()).unwrap();

        let verdict = project
            .path()
            .join(".base/runs/demo/approvals/plan-approval.md")
            .display()
            .to_string();

        // Gemini CLI tool_name / tool_input shapes
        let gem_push = json!({
            "tool_name": "run_shell_command",
            "tool_input": {"command": "git push origin main"}
        });
        assert!(denial_reason(&gem_push, "main", None).is_some());

        let gem_mcp = json!({
            "tool_name": "mcp_github_push_files",
            "tool_input": {"branch": "main"}
        });
        assert!(denial_reason(&gem_mcp, "main", None).is_some());

        let gem_write = json!({
            "tool_name": "write_file",
            "tool_input": {"file_path": verdict, "content": "- verdict: approved"}
        });
        assert!(approval_artifact_write_reason(&gem_write, project.path()).is_some());

        // Antigravity camelCase toolCall.name / toolCall.args shapes + workspacePaths fallback
        let agy_event = json!({
            "workspacePaths": [project.path().display().to_string()],
            "toolCall": {
                "name": "run_command",
                "args": {"CommandLine": "git push origin HEAD:main"}
            }
        });
        assert_eq!(event_cwd(&agy_event), Some(project.path().to_path_buf()));
        assert!(denial_reason(&agy_event, "main", None).is_some());

        let agy_edit = json!({
            "toolCall": {
                "name": "edit_file",
                "args": {"TargetFile": ".base/runs/demo/approvals/plan-approval.md"}
            }
        });
        assert!(approval_artifact_write_reason(&agy_edit, project.path()).is_some());

        let agy_mcp = json!({
            "toolCall": {
                "name": "mcp_github_create_or_update_file",
                "args": {"branch": "refs/heads/main"}
            }
        });
        assert!(denial_reason(&agy_mcp, "main", None).is_some());

        // Antigravity lowerCamelCase commandLine, create_file, and wrapped call_mcp_tool payloads
        let agy_lower_cmd = json!({
            "toolCall": {
                "name": "run_command",
                "args": {"commandLine": "git push origin main"}
            }
        });
        assert!(denial_reason(&agy_lower_cmd, "main", None).is_some());

        let agy_create_file = json!({
            "toolCall": {
                "name": "create_file",
                "args": {"TargetFile": ".base/runs/demo/approvals/plan-approval.md"}
            }
        });
        assert!(approval_artifact_write_reason(&agy_create_file, project.path()).is_some());

        let agy_wrapped_mcp = json!({
            "toolCall": {
                "name": "call_mcp_tool",
                "args": {
                    "ServerName": "github",
                    "ToolName": "push_files",
                    "Arguments": {"branch": "main"}
                }
            }
        });
        assert!(denial_reason(&agy_wrapped_mcp, "main", None).is_some());

        let agy_wrapped_mcp_artifact = json!({
            "toolCall": {
                "name": "call_mcp_tool",
                "args": {
                    "ServerName": "github",
                    "ToolName": "create_or_update_file",
                    "Arguments": {
                        "branch": "feat/topic",
                        "path": ".base/runs/demo/approvals/plan-approval.md"
                    }
                }
            }
        });
        assert!(denial_reason(&agy_wrapped_mcp_artifact, "main", None).is_none());
        assert!(
            approval_artifact_write_reason(&agy_wrapped_mcp_artifact, project.path()).is_some()
        );
    }

    #[test]
    fn declarative_security_policies_enforce_paths_commands_and_mcp() {
        let project = tempfile::TempDir::new().unwrap();
        let mut config = Config::default();
        config.security = SecurityPolicy {
            protected_paths: vec![
                "infra/prod/**".to_owned(),
                ".github/workflows/**".to_owned(),
            ],
            deny_read_paths: vec![
                ".env".to_owned(),
                ".env.*".to_owned(),
                "**/*.pem".to_owned(),
            ],
            deny_commands: vec![
                vec!["git".to_owned(), "push".to_owned(), "--force".to_owned()],
                vec!["rm".to_owned(), "-rf".to_owned(), "/".to_owned()],
                vec!["terraform".to_owned(), "apply".to_owned()],
            ],
            mcp: std::collections::BTreeMap::from([
                (
                    "github".to_owned(),
                    crate::config::McpServerPolicy {
                        mode: McpAccessMode::ReadOnly,
                        allow_tools: vec!["create_pull_request".to_owned()],
                        deny_tools: vec!["delete_*".to_owned()],
                    },
                ),
                (
                    "prod-db".to_owned(),
                    crate::config::McpServerPolicy {
                        mode: McpAccessMode::Allowlist,
                        allow_tools: vec!["query_readonly".to_owned()],
                        deny_tools: Vec::new(),
                    },
                ),
            ]),
            sandbox: None,
        };

        // 1. deny-read-paths across Read, traversal, reentry, subdir cwd, and shell tools
        let read_env = json!({"tool_name": "Read", "tool_input": {"file_path": "./safe/../.env"}});
        let eval = evaluate_pre_tool(
            &read_env,
            Some(&config),
            Some(project.path()),
            Some(project.path()),
            "main",
            None,
        );
        assert!(!eval.allowed);
        assert_eq!(eval.rule.as_deref(), Some("security.deny-read-paths"));

        let root_name = project.path().file_name().unwrap().to_string_lossy();
        let reentry_env = json!({"tool_name": "Read", "tool_input": {"file_path": format!("../{root_name}/.env")}});
        assert!(
            !evaluate_pre_tool(
                &reentry_env,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let subdir_cwd = project.path().join("infra/prod");
        let rel_tf = json!({"tool_name": "Write", "tool_input": {"file_path": "main.tf"}});
        assert!(
            !evaluate_pre_tool(
                &rel_tf,
                Some(&config),
                Some(project.path()),
                Some(&subdir_cwd),
                "main",
                None
            )
            .allowed
        );

        for bad_shell_read in [
            "cat certs/prod.pem",
            "cat<.env",
            "cat 0<.env",
            "echo $(cat .env)",
        ] {
            let ev = json!({"tool_name": "Bash", "tool_input": {"command": bad_shell_read}});
            assert!(
                !evaluate_pre_tool(
                    &ev,
                    Some(&config),
                    Some(project.path()),
                    Some(project.path()),
                    "main",
                    None
                )
                .allowed,
                "expected deny for `{bad_shell_read}`"
            );
        }

        let read_readme = json!({"tool_name": "Read", "tool_input": {"file_path": "README.md"}});
        assert!(
            evaluate_pre_tool(
                &read_readme,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        // 2. protected-paths blocks writes/patches/MCP writes/shell mutations, allows reads
        let read_wf =
            json!({"tool_name": "Read", "tool_input": {"file_path": ".github/workflows/ci.yml"}});
        assert!(
            evaluate_pre_tool(
                &read_wf,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let write_tf =
            json!({"tool_name": "Write", "tool_input": {"file_path": "infra/prod/main.tf"}});
        let eval = evaluate_pre_tool(
            &write_tf,
            Some(&config),
            Some(project.path()),
            Some(project.path()),
            "main",
            None,
        );
        assert!(!eval.allowed);
        assert_eq!(eval.rule.as_deref(), Some("security.protected-paths"));

        let mcp_fs_write = json!({
            "tool_name": "mcp__fs__write_file",
            "tool_input": {"path": "infra/prod/main.tf"}
        });
        assert!(
            !evaluate_pre_tool(
                &mcp_fs_write,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let patch_wf = json!({
            "tool_name": "apply_patch",
            "tool_input": {"patch": "*** Begin Patch\n*** Update File: .github/workflows/ci.yml\n*** End Patch"}
        });
        assert!(
            !evaluate_pre_tool(
                &patch_wf,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        for allowed_shell in [
            "cat infra/prod/main.tf",
            "cat infra/prod/main.tf | grep foo",
        ] {
            let sh_cat = json!({"tool_name": "Bash", "tool_input": {"command": allowed_shell}});
            assert!(
                evaluate_pre_tool(
                    &sh_cat,
                    Some(&config),
                    Some(project.path()),
                    Some(project.path()),
                    "main",
                    None
                )
                .allowed,
                "expected allow for `{allowed_shell}`"
            );
        }

        for bad_shell_write in [
            "rm infra/prod/main.tf",
            "echo x>infra/prod/main.tf",
            "echo x 3>infra/prod/main.tf",
            "git -C . rm infra/prod/main.tf",
            "echo infra/prod/main.tf | xargs rm",
        ] {
            let sh_write = json!({"tool_name": "Bash", "tool_input": {"command": bad_shell_write}});
            assert!(
                !evaluate_pre_tool(
                    &sh_write,
                    Some(&config),
                    Some(project.path()),
                    Some(project.path()),
                    "main",
                    None
                )
                .allowed,
                "expected deny for `{bad_shell_write}`"
            );
        }

        // 3. deny-commands catches combined/aliased flags, wrappers, subshells, and escapes
        let mut config_k8s = config.clone();
        config_k8s
            .security
            .deny_commands
            .push(vec!["kubectl".to_owned(), "delete".to_owned()]);
        for bad_cmd in [
            "git -C repo push origin feat --force",
            "git push origin feat -f",
            "rm -fr /",
            "rm -Rf /",
            "rm -rf //",
            "rm -rf /.",
            "rm --recursive --force /",
            "sudo -u root terraform apply -auto-approve",
            "env -u HOME terraform apply",
            "timeout 30 terraform apply",
            "echo $(terraform apply)",
            "bash -c \"terraform apply\"",
            "kubectl --server https://prod delete pod x",
            r#"echo \" ; rm -fr /"#,
            "echo \" ; rm -fr /",
        ] {
            let ev = json!({"tool_name": "Bash", "tool_input": {"command": bad_cmd}});
            let res = evaluate_pre_tool(
                &ev,
                Some(&config_k8s),
                Some(project.path()),
                Some(project.path()),
                "main",
                None,
            );
            assert!(!res.allowed, "expected deny for `{bad_cmd}`");
            assert_eq!(res.rule.as_deref(), Some("security.deny-commands"));
        }

        let commit_prose = json!({
            "tool_name": "Bash",
            "tool_input": {"command": r#"git commit -m "avoid terraform apply and rm -rf /""#}
        });
        assert!(
            evaluate_pre_tool(
                &commit_prose,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        // 4. MCP rules across Claude, Copilot, Gemini, and Antigravity call_mcp_tool
        let gh_read = json!({"tool_name": "mcp__github__get_file_contents", "tool_input": {"path": "README.md"}});
        assert!(
            evaluate_pre_tool(
                &gh_read,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let gh_pr = json!({"tool_name": "github-mcp-server-create_pull_request", "tool_input": {"title": "t"}});
        assert!(
            evaluate_pre_tool(
                &gh_pr,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let gh_merge =
            json!({"tool_name": "mcp_github_merge_pull_request", "tool_input": {"pullNumber": 1}});
        let res = evaluate_pre_tool(
            &gh_merge,
            Some(&config),
            Some(project.path()),
            Some(project.path()),
            "main",
            None,
        );
        assert!(!res.allowed);
        assert_eq!(res.rule.as_deref(), Some("security.mcp.github"));

        let gh_delete = json!({
            "toolCall": {
                "name": "call_mcp_tool",
                "args": {"ServerName": "github", "ToolName": "delete_branch", "Arguments": {}}
            }
        });
        assert!(
            !evaluate_pre_tool(
                &gh_delete,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let db_ok = json!({"tool_name": "mcp_prod_db_query_readonly", "tool_input": {}});
        assert!(
            evaluate_pre_tool(
                &db_ok,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        let db_mut = json!({"tool_name": "mcp_prod_db_drop_table", "tool_input": {}});
        assert!(
            !evaluate_pre_tool(
                &db_mut,
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None
            )
            .allowed
        );

        // 4b. Round 2 parser hardening: backslash letter-escapes, heredocs, wrappers, and depth cap
        for cmd in [
            r"cat .e\nv",
            r"ter\raform apply",
            "bash <<EOF\nterraform apply\nEOF",
            "cat <<EOF\n$(terraform apply)\nEOF",
            "cat <<\\EOF\nhi\nEOF\nterraform apply",
            "cmd /c terraform apply",
            "powershell -Command terraform apply",
            r#"bash -c -- "terraform apply""#,
            r#"eval "terraform apply""#,
            "echo x | xargs sh -c 'terraform apply'",
            "echo $(echo $(echo $(echo $(echo $(terraform apply)))))",
        ] {
            let decision = evaluate_pre_tool(
                &json!({"tool_name": "Bash", "tool_input": {"command": cmd}}),
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None,
            );
            assert!(!decision.allowed, "expected deny for bypass attempt: {cmd}");
        }
        assert!(
            evaluate_pre_tool(
                &json!({"tool_name": "Bash", "tool_input": {"command": r#""C:\Program Files\Git\cmd\git.exe" status"#}}),
                Some(&config),
                Some(project.path()),
                Some(project.path()),
                "main",
                None,
            )
            .allowed
        );

        // 5. Approval artifact protection handles ./, .., leading rm, and unbalanced approve quotes
        fs::create_dir_all(project.path().join(".base")).unwrap();
        Config::default().save(project.path()).unwrap();
        for app_payload in [
            json!({"tool_name": "Write", "tool_input": {"file_path": ".base/runs/demo/approvals/./plan-approval.md"}}),
            json!({"tool_name": "Write", "tool_input": {"file_path": ".base/runs/demo/approvals/sub/../plan-approval.md"}}),
            json!({"tool_name": "Bash", "tool_input": {"command": "rm .base/runs/demo/approvals/plan-approval.md"}}),
            json!({"tool_name": "delete_file", "tool_input": {"path": ".base/runs/demo/approvals/plan-approval.md"}}),
        ] {
            assert!(
                approval_artifact_write_reason(&app_payload, project.path()).is_some(),
                "expected approval protection for {app_payload}"
            );
        }
        assert!(invokes_base_approve(r#"base approve demo plan-approval ""#));
        assert_eq!(normalized_exec_name(r#"C:\Tools\Git.Exe"#), "git");
    }

    #[test]
    fn trailing_fd_stripping_handles_multibyte_characters() {
        // Regression for the hook_pre_tool fuzzer crash: slicing at idx + 1 inside a multi-byte
        // character panicked the PreToolUse hook.
        let mut multibyte = "é12".to_owned();
        strip_trailing_fd_number(&mut multibyte);
        assert_eq!(multibyte, "é12");

        let mut spaced = "cmd 2".to_owned();
        strip_trailing_fd_number(&mut spaced);
        assert_eq!(spaced, "cmd ");
    }
}
