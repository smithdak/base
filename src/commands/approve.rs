use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;

use crate::cli::ApproveArgs;
use crate::config::{Config, GateKind, validate_id};
use crate::integrity::{
    ApprovalSigningFields, RelativePathState, canonical_approval_signing_payload, digest,
    hmac_sha256_hex, load_signing_key, probe_relative_path, read_safe_relative_file,
};

use super::verify::latest_passing_verifier_evidence_checked;
use super::{print_json, validate_run_slug};

const AGENT_SESSION_ENV_MARKERS: [&str; 8] = [
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CODEX_THREAD_ID",
    "CURSOR_AGENT",
    "GEMINI_CLI",
    "ANTIGRAVITY_AGENT",
    "GITHUB_COPILOT_CLI",
    "BASE_AGENT_SESSION",
];

fn in_agent_session() -> Option<&'static str> {
    AGENT_SESSION_ENV_MARKERS.into_iter().find(|var| {
        std::env::var_os(var).is_some_and(|val| !val.is_empty() && val != "0" && val != "false")
    })
}

#[derive(Debug, Serialize)]
struct ApprovalReport {
    run: String,
    gate: String,
    verdict: &'static str,
    by: String,
    at: String,
    path: String,
    request_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    required_verifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    git_head: Option<String>,
    signed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
}

pub fn run(project_root: &Path, args: ApproveArgs, json: bool) -> Result<()> {
    validate_run_slug(&args.run)?;
    if let Some(suite) = &args.require_verifier {
        validate_id(suite, "verifier suite")?;
    }
    let signing_key = if args.sign {
        Some(load_signing_key(args.key_file.as_deref())?.ok_or_else(|| {
            anyhow::anyhow!(
                "--sign requires `--key-file <PATH>` or the `BASE_SIGNING_KEY` environment variable"
            )
        })?)
    } else {
        if let Some(marker) = in_agent_session() {
            bail!(
                "`base approve` refused inside agent session (`{marker}` is set); run from a human terminal or authenticate with `--sign`"
            );
        }
        None
    };

    let config = Config::load(project_root)?;
    let Some(gate) = config.gate(&args.gate) else {
        bail!(
            "unknown gate `{}`; declare it in .base/base.toml",
            args.gate
        );
    };
    if gate.kind != GateKind::StageApproval {
        bail!("gate `{}` is not a stage-approval gate", args.gate);
    }
    if let (Some(configured), Some(cli_suite)) = (&gate.require_verifier, &args.require_verifier)
        && configured != cli_suite
    {
        bail!(
            "gate `{}` requires verifier `{configured}` and cannot be overridden with `{cli_suite}`",
            gate.id
        );
    }
    let effective_verifier = args
        .require_verifier
        .as_deref()
        .or(gate.require_verifier.as_deref())
        .map(str::to_owned);

    let run_folder = project_root.join(".base/runs").join(&args.run);
    if !run_folder.is_dir() {
        bail!("no run folder at .base/runs/{}", args.run);
    }

    let request_relative = gate.request_path();
    let req_project_rel = format!(".base/runs/{}/{}", args.run, request_relative);
    let req_bytes = match read_safe_relative_file(project_root, &req_project_rel)? {
        Some(bytes) => bytes,
        None => {
            let request = run_folder.join(&request_relative);
            if fs::symlink_metadata(&request).is_ok() {
                bail!(
                    "pending request `.base/runs/{}/{}` traverses a symlink or is not a regular file",
                    args.run,
                    request_relative
                );
            }
            bail!(
                "gate `{}` has no pending request at .base/runs/{}/{}; verdicts cannot be recorded before the stage requests one",
                args.gate,
                args.run,
                request_relative
            );
        }
    };
    let request_sha256 = digest(&req_bytes);

    let relative = gate.approval_path();
    let app_project_rel = format!(".base/runs/{}/{}", args.run, relative);
    if let RelativePathState::LinkOrReparse(at) =
        probe_relative_path(project_root, &app_project_rel)?
    {
        bail!("approval path `{at}` traverses a symlink or reparse point");
    }
    let artifact = run_folder.join(&relative);
    if fs::symlink_metadata(&artifact).is_ok() {
        bail!(
            "approval record already exists at .base/runs/{}/{relative}; verdicts are immutable — a changed decision belongs in a new run",
            args.run
        );
    }

    let verdict = if args.deny { "denied" } else { "approved" };
    let by = args
        .by
        .clone()
        .unwrap_or_else(|| decider(project_root))
        .trim()
        .to_owned();
    validate_field(&by, "approval decider")?;
    let trimmed_note = args.note.as_deref().map(|n| n.trim().to_owned());
    if let Some(note) = &trimmed_note {
        validate_field(note, "approval note")?;
    }
    let at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);

    let evidence_match = if !args.deny
        && let Some(suite) = effective_verifier.as_deref()
    {
        Some(latest_passing_verifier_evidence_checked(
            project_root,
            &args.run,
            suite,
            signing_key.as_deref(),
            signing_key.is_some(),
        )?)
    } else {
        None
    };

    let git_head = git_head_sha(project_root);
    let required_verifier = if !args.deny { effective_verifier } else { None };
    let evidence_path = evidence_match.as_ref().map(|m| m.path.clone());
    let evidence_sha256 = evidence_match.as_ref().map(|m| m.sha256.clone());

    let signature = signing_key.as_deref().map(|key| {
        let payload = canonical_approval_signing_payload(&ApprovalSigningFields {
            run: &args.run,
            gate: &gate.id,
            verdict,
            by: &by,
            at: &at,
            note: trimmed_note.as_deref(),
            request_sha256: &request_sha256,
            required_verifier: required_verifier.as_deref(),
            evidence_path: evidence_path.as_deref(),
            evidence_sha256: evidence_sha256.as_deref(),
            git_head: git_head.as_deref(),
        });
        hmac_sha256_hex(key, &payload)
    });

    let mut record = format!(
        "# Gate decision: {verdict}\n\n- gate: {}\n- run: {}\n- verdict: {verdict}\n- by: {by}\n- at: {at}\n",
        gate.id, args.run
    );
    if let Some(note) = &trimmed_note {
        record.push_str(&format!("- note: {note}\n"));
    }
    record.push_str(&format!("- request-sha256: {request_sha256}\n"));
    if let Some(suite) = &required_verifier {
        record.push_str(&format!("- required-verifier: {suite}\n"));
    }
    if let Some(path) = &evidence_path {
        record.push_str(&format!("- evidence-path: {path}\n"));
    }
    if let Some(sha) = &evidence_sha256 {
        record.push_str(&format!("- evidence-sha256: {sha}\n"));
    }
    if let Some(head) = &git_head {
        record.push_str(&format!("- git-head: {head}\n"));
    }
    if let Some(sig) = &signature {
        record.push_str("- signature-alg: hmac-sha256\n");
        record.push_str(&format!("- signature: {sig}\n"));
    }

    let parent = artifact.parent().expect("approval artifact has parent");
    fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("cannot reserve temporary file under {}", parent.display()))?;
    std::io::Write::write_all(&mut tmp, record.as_bytes())
        .with_context(|| format!("cannot write {}", artifact.display()))?;
    tmp.as_file()
        .sync_all()
        .with_context(|| format!("cannot sync {}", artifact.display()))?;
    if let Err(err) = tmp.persist_noclobber(&artifact) {
        if err.error.kind() == io::ErrorKind::AlreadyExists {
            bail!(
                "approval record already exists at .base/runs/{}/{relative}; verdicts are immutable — a changed decision belongs in a new run",
                args.run
            );
        }
        return Err(err.error).with_context(|| format!("cannot write {}", artifact.display()));
    }

    let report = ApprovalReport {
        path: format!(".base/runs/{}/{relative}", args.run),
        run: args.run,
        gate: gate.id.clone(),
        verdict,
        by,
        at,
        request_sha256,
        required_verifier,
        evidence_path,
        evidence_sha256,
        git_head,
        signed: signature.is_some(),
        signature,
    };
    if json {
        return print_json(&report);
    }
    println!(
        "recorded {} for gate `{}` on run {} at {}",
        report.verdict, report.gate, report.run, report.path
    );
    Ok(())
}

pub(super) fn git_head_sha(project_root: &Path) -> Option<String> {
    Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|head| !head.is_empty() && !head.contains(['\r', '\n']))
}

fn validate_field(value: &str, kind: &str) -> Result<()> {
    if value.trim().is_empty() || value.contains(['\r', '\n']) {
        bail!("{kind} must be one non-empty line");
    }
    Ok(())
}

fn decider(project_root: &Path) -> String {
    let git_name = Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["config", "user.name"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|name| !name.is_empty());
    git_name
        .or_else(|| std::env::var("USERNAME").ok())
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_else(|| "unknown".to_owned())
}
