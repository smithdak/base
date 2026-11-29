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
            let features = ["pre-tool", "policy"];
            for feature in require_features {
                if !features.contains(&feature.as_str()) {
                    bail!("Base hook protocol 1 does not support required feature `{feature}`");
                }
            }
            println!(
                "{}",
                json!({
                    "protocol": 1,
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
        HookCommand::Policy { id, target } => run_policy(&id, target),
        HookCommand::ClaudePreTool { default_branch } => pre_tool(Target::Claude, &default_branch),
    }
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
    let effective_cwd = cwd.or(project_root);

    if let Some(reason) = effective_config.and_then(|cfg| {
        approval_artifact_write_reason_with_config(event, cfg, project_root, effective_cwd)
    }) {
        return PreToolEvaluation {
            allowed: false,
            rule: Some("stage-approval-artifact".to_owned()),
            reason: Some(reason),
        };
    }

    if let Some(security) = effective_config
        .map(|cfg| &cfg.security)
        .filter(|sec| !sec.is_empty())
        && let Some((rule, reason)) =
            security_denial_reason(event, security, project_root, effective_cwd)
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

    // Gate scan fails open: a filesystem oddity must not brick the session.
    // Security and standing denials above keep their fail-closed posture.
    if let Some(reason) = project_root.and_then(pending_gate_reason) {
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

fn pre_tool(target: Target, default_branch: &str) -> Result<()> {
    validate_hook_target(target)?;
    let input = read_input()?;
    let event: Value = serde_json::from_str(&input).context("invalid pre-tool hook JSON")?;
    let cwd = event_cwd(&event).or_else(|| std::env::current_dir().ok());
    let project_root = cwd.as_deref().and_then(|dir| find_project_root(dir).ok());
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
    validate_hook_target(target)?;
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

fn validate_hook_target(target: Target) -> Result<()> {
    let _ = target;
    Ok(())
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
        Target::Gemini | Target::Antigravity => json!({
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
    };
    println!("{output}");
}

/// A request is pending until an explicit verdict exists. Approval resumes the
/// planned path; denial terminates that path and allows only the pipeline's
/// aborted-result recording. Malformed verdicts remain fail-closed.
fn pending_gate_reason(project_root: &Path) -> Option<String> {
    let runs = project_root.join(".base/runs");
    if !runs.is_dir() {
        return None;
    }
    let config = Config::load(project_root).ok()?;
    let request_paths: Vec<(String, String)> = config
        .gates
        .iter()
        .filter(|gate| gate.kind == GateKind::StageApproval && gate.satisfied_by.is_some())
        .map(|gate| (gate.id.clone(), gate.request_path()))
        .collect();
    let mut run_directories: Vec<PathBuf> = fs::read_dir(&runs)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    run_directories.sort();
    for run in run_directories {
        for (gate_id, request_path) in &request_paths {
            let path = run.join(request_path.replace('/', std::path::MAIN_SEPARATOR_STR));
            if !path.is_file() {
                continue;
            }
            let response = run.join(
                request_path
                    .strip_suffix(".request")
                    .expect("request paths always have a request suffix")
                    .replace('/', std::path::MAIN_SEPARATOR_STR),
            );
            let pending = path
                .strip_prefix(project_root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let run_and_gate = run_and_gate(&runs, &path, gate_id);
            if response.is_file() {
                let verdict = fs::read_to_string(&response).ok().and_then(|source| {
                    source.lines().find_map(|line| {
                        line.trim()
                            .strip_prefix("- verdict:")
                            .map(str::trim)
                            .map(str::to_owned)
                    })
                });
                match verdict.as_deref() {
                    Some("approved") => continue,
                    Some("denied") => continue,
                    _ => {
                        return Some(format!(
                            "base stage gate: {run_and_gate} has a malformed verdict artifact; mutation remains denied"
                        ));
                    }
                }
            }
            return Some(format!(
                "base stage gate: {run_and_gate} awaits a human verdict ({pending} has no response). Record one from your own terminal: `base approve {}` or `base approve {} --deny`. Mutating tools stay denied until the verdict artifact exists.",
                run_and_gate, run_and_gate
            ));
        }
    }
    None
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
    } else if is_write_file_tool(&tool) {
        patch_targeted || path_fields_target_approval(input, None, &approvals, project_root, cwd)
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
        .any(|path| path_targets_approval(path, approvals, project_root, cwd))
}

fn path_fields_target_approval(
    value: &Value,
    field: Option<&str>,
    approvals: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            path_fields_target_approval(
                value,
                Some(&key.to_ascii_lowercase()),
                approvals,
                project_root,
                cwd,
            )
        }),
        Value::Array(values) => values
            .iter()
            .any(|value| path_fields_target_approval(value, field, approvals, project_root, cwd)),
        Value::String(path)
            if field.is_some_and(|field| field.contains("path") || field.contains("file")) =>
        {
            path_targets_approval(path, approvals, project_root, cwd)
        }
        _ => false,
    }
}

fn path_targets_approval(
    path: &str,
    approvals: &[String],
    project_root: Option<&Path>,
    cwd: Option<&Path>,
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
        approvals.iter().any(|approval| {
            let app_lower = approval.to_ascii_lowercase();
            cand_lower == app_lower || cand_lower.ends_with(&format!("/{app_lower}"))
        })
    })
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
        let cleaned = token.replace('\\', "/").to_ascii_lowercase();
        approvals.iter().any(|approval| {
            let req = format!("{}.request", approval.to_ascii_lowercase());
            cleaned == req || cleaned.ends_with(&format!("/{req}"))
        })
    };
    match extract_all_shell_segments(command) {
        Ok(parsed) => {
            for seg in &parsed.segments {
                let mutates = seg.has_redirect_write
                    || segment_mutates_files(&seg.tokens)
                    || parsed.mutating_pipelines.contains(&seg.pipeline_id);
                if !mutates {
                    continue;
                }
                for token in &seg.tokens {
                    for cand in shell_token_path_candidates(token) {
                        if !is_request_token(cand)
                            && path_targets_approval(cand, approvals, project_root, cwd)
                        {
                            return true;
                        }
                    }
                }
            }
            false
        }
        Err(()) => {
            // Fail closed on unbalanced quotes if a mutating marker & non-.request approval path appear.
            let lower = command.replace('\\', "/").to_ascii_lowercase();
            let mut without_requests = lower.clone();
            for approval in approvals {
                let req = format!("{}.request", approval.to_ascii_lowercase());
                without_requests = without_requests.replace(&req, "<base-request>");
            }
            let names_path = approvals
                .iter()
                .any(|approval| without_requests.contains(&approval.to_ascii_lowercase()));
            names_path && raw_shell_looks_mutating(&lower)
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
            "bash" | "shell" | "shell_command" | "run_shell_command" | "run_command"
        )
}

fn parse_mcp_server_and_tool(
    raw_tool: &str,
    configured: &std::collections::BTreeMap<String, crate::config::McpServerPolicy>,
) -> Option<(String, String)> {
    let lower = raw_tool.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("mcp__") {
        let (server, tool) = rest.split_once("__")?;
        return Some((server.to_owned(), tool.to_owned()));
    }
    if let Some((server, tool)) = lower.split_once("-mcp-server-") {
        return Some((server.to_owned(), tool.to_owned()));
    }
    if let Some(rest) = lower.strip_prefix("mcp_") {
        let mut servers: Vec<&str> = configured.keys().map(String::as_str).collect();
        servers.sort_by_key(|key| std::cmp::Reverse(key.len()));
        for server in servers {
            let exact = format!("{server}_");
            let underscored = format!("{}_", server.replace('-', "_"));
            if let Some(tool) = rest
                .strip_prefix(&exact)
                .or_else(|| rest.strip_prefix(&underscored))
            {
                return Some((server.to_owned(), tool.to_owned()));
            }
        }
        if let Some((server, tool)) = rest.split_once('_') {
            return Some((server.to_owned(), tool.to_owned()));
        }
    }
    None
}

fn is_read_only_mcp_tool(tool: &str) -> bool {
    let lower = tool.to_ascii_lowercase();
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
    let policy = security.mcp.get(&server)?;
    let rule = format!("security.mcp.{server}");

    if policy
        .deny_tools
        .iter()
        .any(|glob| tool_glob_match(glob, &tool))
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
        .any(|glob| tool_glob_match(glob, &tool));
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

fn is_write_file_tool(tool_lower: &str) -> bool {
    if matches!(
        tool_lower,
        "write"
            | "edit"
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
    ) || github_branch_write_tool(tool_lower)
    {
        return true;
    }
    let empty_map = std::collections::BTreeMap::new();
    if let Some((_, mcp_tool)) = parse_mcp_server_and_tool(tool_lower, &empty_map) {
        return !is_read_only_mcp_tool(&mcp_tool);
    }
    false
}

fn resolve_repo_path_candidates(
    raw: &str,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Vec<String> {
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
    if exec == "git" {
        let mut idx = 0usize;
        while idx < args.len() && args[idx].starts_with('-') {
            let flag = args[idx].as_str();
            idx += 1;
            if !flag.contains('=')
                && matches!(
                    flag,
                    "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace"
                )
                && idx < args.len()
            {
                idx += 1;
            }
        }
        return args.get(idx).is_some_and(|sub| {
            matches!(
                sub.as_str(),
                "rm" | "mv" | "checkout" | "restore" | "clean" | "apply" | "reset"
            )
        });
    }
    false
}

fn segment_mutates_files(tokens: &[String]) -> bool {
    let Some((_, exec, args)) = unwrap_command_tokens(tokens) else {
        return false;
    };
    if exec == "xargs" {
        let mut idx = 0usize;
        while idx < args.len() && args[idx].starts_with('-') {
            let flag = args[idx].as_str();
            idx += 1;
            if !flag.contains('=')
                && matches!(flag, "-n" | "-L" | "-I" | "-P" | "-d" | "-E" | "-a")
                && idx < args.len()
            {
                idx += 1;
            }
        }
        if let Some((_, sub_exec, sub_args)) = unwrap_command_tokens(&args[idx..]) {
            return command_exec_looks_mutating(&sub_exec, sub_args);
        }
        return false;
    }
    command_exec_looks_mutating(&exec, args)
}

fn raw_shell_looks_mutating(lower: &str) -> bool {
    lower.contains('>')
        || [
            "rm",
            "mv",
            "cp",
            "tee",
            "sed",
            "chmod",
            "chown",
            "touch",
            "truncate",
            "dd",
            "patch",
            "apply_patch",
            "set-content",
            "out-file",
            "add-content",
            "new-item",
            "remove-item",
            "move-item",
            "copy-item",
            "clear-content",
            "xargs",
        ]
        .iter()
        .any(|kw| {
            lower
                .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                .any(|w| w == *kw)
        })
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

    let is_write = is_write_file_tool(&tool);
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

fn wrapper_flag_takes_value(exec: &str, flag: &str) -> bool {
    if flag.contains('=') {
        return false;
    }
    match exec {
        "sudo" | "doas" => matches!(
            flag,
            "-u" | "--user" | "-g" | "--group" | "-C" | "-h" | "-p" | "-r" | "-t"
        ),
        "env" => matches!(
            flag,
            "-u" | "--unset" | "-C" | "--chdir" | "-S" | "--split-string"
        ),
        "nice" => matches!(flag, "-n" | "--adjustment"),
        "stdbuf" => matches!(
            flag,
            "-i" | "--input" | "-o" | "--output" | "-e" | "--error"
        ),
        "timeout" => matches!(flag, "-k" | "--kill-after" | "-s" | "--signal"),
        "ionice" | "chrt" => matches!(flag, "-c" | "--class" | "-n" | "--classdata" | "-p"),
        _ => false,
    }
}

fn unwrap_command_tokens(tokens: &[String]) -> Option<(usize, String, &[String])> {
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
        if is_wrapper_command(&exec) {
            idx += 1;
            while idx < tokens.len() {
                let arg = &tokens[idx];
                if arg == "--" {
                    idx += 1;
                    break;
                }
                if arg.starts_with('-') {
                    idx += 1;
                    if wrapper_flag_takes_value(&exec, arg) && idx < tokens.len() {
                        idx += 1;
                    }
                    continue;
                }
                if arg.contains('=') {
                    idx += 1;
                    continue;
                }
                if exec == "timeout" && arg.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    idx += 1;
                    continue;
                }
                break;
            }
            continue;
        }
        return Some((idx, exec, &tokens[idx + 1..]));
    }
    None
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
            if arg == "-f"
                || arg == "--force"
                || arg
                    .strip_prefix("--force")
                    .is_some_and(|rest| rest.starts_with('='))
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

fn segment_matches_deny_command(tokens: &[String], pattern: &[String]) -> bool {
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
    let tool_name = tool_name.to_ascii_lowercase();
    if !tool_name.starts_with("mcp__github__")
        && !tool_name.starts_with("github-mcp-server-")
        && !tool_name.starts_with("mcp_github_")
    {
        return false;
    }
    [
        "push_files",
        "create_or_update_file",
        "delete_file",
        "update_file",
    ]
    .iter()
    .any(|operation| tool_name.ends_with(operation))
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

fn split_raw_words_with_redirects(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    for raw in command
        .split(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '{' | '}' | '"' | '\'')
        })
        .filter(|w| !w.is_empty())
    {
        words.push(raw.to_owned());
        if raw.contains('\\') {
            // Preserve both Windows slash interpretation and POSIX letter-escape removal.
            words.push(raw.replace('\\', "/"));
            words.push(raw.replace('\\', ""));
        }
    }
    words
}

fn is_shell_exec(exec: &str) -> bool {
    matches!(
        exec,
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "pwsh" | "powershell" | "cmd"
    )
}

fn subshell_inner_command(tokens: &[String]) -> Option<String> {
    let (_, exec, args) = unwrap_command_tokens(tokens)?;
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
    if exec == "xargs" {
        let mut idx = 0usize;
        while idx < args.len() && args[idx].starts_with('-') {
            let flag = args[idx].as_str();
            idx += 1;
            if !flag.contains('=')
                && matches!(flag, "-n" | "-L" | "-I" | "-P" | "-d" | "-E" | "-a")
                && idx < args.len()
            {
                idx += 1;
            }
        }
        return subshell_inner_command(&args[idx..]);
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
            let mut sub_depth = 1usize;
            let mut sub_single = false;
            let mut sub_double = false;
            while i < chars.len() && sub_depth > 0 {
                let c = chars[i];
                if sub_single {
                    if c == '\'' {
                        sub_single = false;
                    }
                } else if c == '\\' && i + 1 < chars.len() {
                    i += 1;
                } else if c == '\'' && !sub_double {
                    sub_single = true;
                } else if c == '"' {
                    sub_double = !sub_double;
                } else if !sub_double && c == '(' {
                    sub_depth += 1;
                } else if !sub_double && c == ')' {
                    sub_depth -= 1;
                    if sub_depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            if sub_depth == 0 {
                nested.push(chars[start..i].iter().collect());
            }
            i += 1;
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
                nested.push(chars[start..i].iter().collect());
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

fn extract_all_shell_segments(command: &str) -> std::result::Result<ParsedShell, ()> {
    let mut segments = Vec::new();
    let mut pipeline_counter = 0usize;
    extract_shell_segments_depth(command, 0, &mut pipeline_counter, &mut segments)?;
    let mut mutating_pipelines = std::collections::BTreeSet::new();
    for seg in &segments {
        if !seg.tokens.is_empty()
            && unwrap_command_tokens(&seg.tokens).is_some_and(|(_, exec, _)| exec == "xargs")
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
            let mut sub_depth = 1usize;
            let mut sub_single = false;
            let mut sub_double = false;
            while i < chars.len() && sub_depth > 0 {
                let c = chars[i];
                if sub_single {
                    if c == '\'' {
                        sub_single = false;
                    }
                } else if c == '\\' && i + 1 < chars.len() {
                    i += 1;
                } else if c == '\'' && !sub_double {
                    sub_single = true;
                } else if c == '"' {
                    sub_double = !sub_double;
                } else if !sub_double && c == '(' {
                    sub_depth += 1;
                } else if !sub_double && c == ')' {
                    sub_depth -= 1;
                    if sub_depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            if sub_depth != 0 {
                return Err(());
            }
            let inner: String = chars[start..i].iter().collect();
            nested_commands.push(inner);
            current.push(' ');
            i += 1;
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
            nested_commands.push(inner);
            current.push(' ');
            i += 1;
            continue;
        }

        if ch == '\'' && !in_double {
            in_single = true;
            current.push(ch);
            i += 1;
            continue;
        }
        if ch == '"' {
            in_double = !in_double;
            current.push(ch);
            i += 1;
            continue;
        }

        if !in_double {
            if matches!(ch, ';' | '\n' | '\r' | '(' | ')' | '{' | '}') {
                flush(
                    &mut current,
                    &mut has_redirect,
                    *pipeline_counter,
                    &mut raw_segments,
                );
                *pipeline_counter += 1;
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
                            let body = body_lines.join("\n");
                            let feeds_shell = raw_segments.iter().any(|(raw_seg, pid, _)| {
                                *pid == hd.pipeline_id
                                    && shell_words::split(raw_seg).ok().is_some_and(|toks| {
                                        unwrap_command_tokens(&toks)
                                            .is_some_and(|(_, exec, _)| is_shell_exec(&exec))
                                    })
                            });
                            if feeds_shell {
                                nested_commands.push(body);
                            } else if !hd.quoted {
                                extract_substitutions_only(&body, &mut nested_commands);
                            }
                        }
                    }
                }
                continue;
            }
            if ch == '&' {
                if chars.get(i + 1) == Some(&'>') {
                    has_redirect = true;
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
                    *pipeline_counter += 1;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if ch == '>' {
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
                if chars.get(i + 1) == Some(&'<') {
                    if chars.get(i + 2) == Some(&'<') {
                        current.push_str("<<<");
                        i += 3;
                    } else {
                        current.push_str("<<");
                        i += 2;
                        let mut k = i;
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

fn invokes_base_approve(command: &str) -> bool {
    match extract_all_shell_segments(command) {
        Ok(parsed) => parsed.segments.iter().any(|seg| {
            seg.tokens
                .windows(2)
                .any(|pair| normalized_exec_name(&pair[0]) == "base" && pair[1] == "approve")
        }),
        Err(()) => {
            let words = split_raw_words_with_redirects(command);
            words
                .windows(2)
                .any(|pair| normalized_exec_name(&pair[0]) == "base" && pair[1] == "approve")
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
            let words: Vec<&str> = command
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '/'))
                .filter(|word| !word.is_empty())
                .collect();
            words.contains(&"git")
                && words.contains(&"push")
                && words.iter().any(|word| {
                    *word == default_branch || word.ends_with(&format!("/{default_branch}"))
                })
        }
    }
}

fn command_pushes_default_branch(
    tokens: &[String],
    default_branch: &str,
    current_branch: Option<&str>,
) -> bool {
    let Some(git_index) = tokens.iter().position(|token| {
        Path::new(token)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case("git"))
    }) else {
        return false;
    };
    let Some(push_offset) = tokens[git_index + 1..]
        .iter()
        .position(|token| token == "push")
    else {
        return false;
    };
    let arguments = &tokens[git_index + push_offset + 2..];
    let non_flags: Vec<&str> = arguments
        .iter()
        .map(String::as_str)
        .filter(|token| !token.starts_with('-'))
        .collect();

    if non_flags.len() < 2 {
        if arguments
            .iter()
            .any(|argument| matches!(argument.as_str(), "--all" | "--mirror"))
        {
            return true;
        }
        return current_branch.is_none_or(|branch| branch == default_branch);
    }
    non_flags[1..].iter().any(|refspec| {
        let refspec = refspec.trim_start_matches('+');
        ((refspec == "HEAD" || refspec == "@") && current_branch == Some(default_branch))
            || refspec == default_branch
            || refspec.ends_with(&format!(":{default_branch}"))
            || refspec.ends_with(&format!("/heads/{default_branch}"))
    })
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
        fs::write(run.join("plan-approval.md.request"), "what needs approval").unwrap();
        let reason = pending_gate_reason(project.path()).expect("pending gate denies");
        assert!(reason.contains("2026-07-15-demo plan-approval"), "{reason}");
        assert!(reason.contains("base approve"), "{reason}");
        fs::write(
            run.join("plan-approval.md"),
            "# Gate decision: approved\n\n- verdict: approved\n",
        )
        .unwrap();
        assert!(pending_gate_reason(project.path()).is_none());

        fs::remove_file(run.join("plan-approval.md")).unwrap();
        fs::write(
            run.join("plan-approval.md"),
            "# Gate decision: denied\n\n- verdict: denied\n",
        )
        .unwrap();
        assert!(pending_gate_reason(project.path()).is_none());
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
}
