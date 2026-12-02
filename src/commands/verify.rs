use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{SecondsFormat, Utc};
use command_group::CommandGroup;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::canon::{Layer, VerifierCheck};
use crate::cli::VerifyArgs;
use crate::integrity::{
    VerifierCheckSigningFields, VerifierSigningFields, canonical_verifier_signing_payload,
    constant_time_eq, hmac_sha256_hex, is_sha256, load_signing_key,
};
use crate::process::{wait_group_timeout, wait_until};

use super::approve::git_head_sha;
use super::{load_project, print_json, validate_run_slug};

const MAX_CAPTURE_BYTES: usize = 1024 * 1024;
const FUTURE_CLOCK_SKEW_MINUTES: i64 = 5;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Pass,
    Fail,
    Inconclusive,
}

#[derive(Debug, Serialize)]
struct VerifyReport {
    suite: String,
    description: String,
    verdict: Verdict,
    started_at: String,
    finished_at: String,
    checks: Vec<CheckReport>,
    evidence_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    git_head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suite_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature_alg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signer_key_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dsse_path: Option<String>,
}

#[derive(Debug, Serialize)]
struct CheckReport {
    id: String,
    argv: Vec<String>,
    cwd: String,
    verdict: Verdict,
    exit_code: Option<i32>,
    duration_ms: i64,
    stdout_bytes: u64,
    stderr_bytes: u64,
    stdout_sha256: String,
    stderr_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    stdout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stderr: Option<String>,
    output_retained: bool,
    output_truncated: bool,
    note: Option<String>,
}

pub fn run(project_root: &Path, args: VerifyArgs, json: bool) -> Result<()> {
    let (_, canon) = load_project(project_root)?;
    let verifier = canon
        .verifiers
        .get(&args.suite)
        .with_context(|| format!("unknown verifier suite `{}`", args.suite))?;
    if verifier.source.layer == Layer::Global {
        bail!(
            "verifier `{}` is global-only; adopt it into the repository before execution",
            args.suite
        );
    }

    let (ed25519_key, hmac_key) = if args.sign {
        if let Some(sk) = crate::attest::try_load_ed25519_secret_key(args.key_file.as_deref())? {
            (Some(sk), None)
        } else {
            let key = load_signing_key(args.key_file.as_deref())?.ok_or_else(|| {
                anyhow::anyhow!(
                    "--sign requires `--key-file <PATH>`, `BASE_ATTEST_KEY` (Ed25519), or `BASE_SIGNING_KEY` (HMAC)"
                )
            })?;
            (None, Some(key))
        }
    } else {
        (None, None)
    };

    let started = Utc::now();
    let evidence_target = args
        .run
        .as_deref()
        .map(|slug| prepare_evidence_target(project_root, slug, &args.suite))
        .transpose()?;
    let suite_sha256 = serde_json::to_vec(&verifier.meta)
        .ok()
        .map(|bytes| crate::integrity::digest(&bytes));
    let git_head = git_head_sha(project_root);

    let mut checks = Vec::new();
    for check in &verifier.meta.checks {
        checks.push(run_check(project_root, check));
    }
    let verdict = if checks.iter().any(|check| check.verdict == Verdict::Fail) {
        Verdict::Fail
    } else if checks
        .iter()
        .any(|check| check.verdict == Verdict::Inconclusive)
    {
        Verdict::Inconclusive
    } else {
        Verdict::Pass
    };
    let finished = Utc::now();
    let started_at = started.to_rfc3339_opts(SecondsFormat::Millis, true);
    let finished_at = finished.to_rfc3339_opts(SecondsFormat::Millis, true);

    let mut report = VerifyReport {
        suite: args.suite.clone(),
        description: verifier.meta.description.clone(),
        verdict,
        started_at: started_at.clone(),
        finished_at: finished_at.clone(),
        checks,
        evidence_path: None,
        sequence: None,
        git_head: git_head.clone(),
        suite_sha256: suite_sha256.clone(),
        signature_alg: None,
        signer_key_id: None,
        signature: None,
        dsse_path: None,
    };

    if let Some(target) = evidence_target {
        let mut sequence = next_evidence_sequence(&target.directory)?;
        for suffix in 1..=1000 {
            let file_name = if suffix == 1 {
                format!(
                    "{}-{}-s{}-p{}.json",
                    args.suite,
                    finished.format("%Y%m%dT%H%M%S%.3fZ"),
                    sequence,
                    std::process::id()
                )
            } else {
                format!(
                    "{}-{}-s{}-p{}-{suffix}.json",
                    args.suite,
                    finished.format("%Y%m%dT%H%M%S%.3fZ"),
                    sequence,
                    std::process::id()
                )
            };
            let dest_path = target.directory.join(&file_name);
            let rel_path = dest_path
                .strip_prefix(project_root)
                .expect("verification evidence is below project")
                .to_string_lossy()
                .replace('\\', "/");

            report.evidence_path = Some(rel_path.clone());
            report.sequence = Some(sequence);
            let mut dsse_envelope: Option<crate::attest::DsseEnvelope> = None;
            if let Some(sk) = ed25519_key.as_ref() {
                let payload = build_verify_signing_payload(
                    &report,
                    Some(rel_path.as_str()),
                    Some(sequence),
                    git_head.as_deref(),
                    suite_sha256.as_deref(),
                );
                let (key_id, sig) = crate::attest::sign_ed25519_bytes(sk, &payload);
                report.signature_alg = Some("ed25519-dsse".to_owned());
                report.signer_key_id = Some(key_id);
                report.signature = Some(sig);
                let dsse_rel = format!("{}.dsse.json", rel_path.trim_end_matches(".json"));
                report.dsse_path = Some(dsse_rel);
                let statement = serde_json::json!({
                    "_type": crate::attest::IN_TOTO_STATEMENT_TYPE,
                    "subject": [{
                        "name": rel_path,
                        "digest": { "sha256": crate::integrity::digest(&payload) }
                    }],
                    "predicateType": crate::attest::VERIFIER_PREDICATE_TYPE,
                    "predicate": {
                        "suite": report.suite,
                        "verdict": report.verdict,
                        "startedAt": report.started_at,
                        "finishedAt": report.finished_at,
                        "sequence": sequence,
                        "gitHead": git_head,
                        "suiteSha256": suite_sha256,
                        "checks": report.checks.iter().map(|c| serde_json::json!({
                            "id": c.id,
                            "verdict": c.verdict,
                            "exitCode": c.exit_code,
                            "stdoutSha256": c.stdout_sha256,
                            "stderrSha256": c.stderr_sha256,
                            "outputTruncated": c.output_truncated
                        })).collect::<Vec<_>>()
                    }
                });
                dsse_envelope = Some(crate::attest::sign_dsse_json(
                    sk,
                    crate::attest::DSSE_PAYLOAD_TYPE,
                    &statement,
                )?);
            } else if let Some(key) = hmac_key.as_deref() {
                let sig = sign_verify_report(
                    key,
                    &report,
                    Some(rel_path.as_str()),
                    Some(sequence),
                    git_head.as_deref(),
                    suite_sha256.as_deref(),
                );
                report.signature_alg = Some("hmac-sha256".to_owned());
                report.signature = Some(sig);
            }

            let dsse_staged =
                if let (Some(env), Some(dsse_rel)) = (dsse_envelope, &report.dsse_path) {
                    let dsse_dest = project_root.join(dsse_rel);
                    let dsse_bytes = serde_json::to_vec_pretty(&env)?;
                    let mut dsse_tmp = tempfile::NamedTempFile::new_in(&target.directory)
                        .with_context(|| {
                            format!(
                                "cannot create temp DSSE sidecar in {}",
                                target.directory.display()
                            )
                        })?;
                    std::io::Write::write_all(&mut dsse_tmp, &dsse_bytes).with_context(|| {
                        format!("cannot write temp DSSE sidecar for {}", dsse_dest.display())
                    })?;
                    dsse_tmp.as_file().sync_all().with_context(|| {
                        format!("cannot sync temp DSSE sidecar for {}", dsse_dest.display())
                    })?;
                    Some((dsse_dest, dsse_tmp))
                } else {
                    None
                };

            let source = serde_json::to_vec_pretty(&report)?;
            let mut tmp =
                tempfile::NamedTempFile::new_in(&target.directory).with_context(|| {
                    format!(
                        "cannot create temp evidence in {}",
                        target.directory.display()
                    )
                })?;
            std::io::Write::write_all(&mut tmp, &source).with_context(|| {
                format!("cannot write temp evidence for {}", dest_path.display())
            })?;
            tmp.as_file().sync_all().with_context(|| {
                format!("cannot sync temp evidence for {}", dest_path.display())
            })?;
            match tmp.persist_noclobber(&dest_path) {
                Ok(_) => {
                    if let Some((dsse_dest, dsse_tmp)) = dsse_staged {
                        dsse_tmp
                            .persist_noclobber(&dsse_dest)
                            .map_err(|err| err.error)
                            .with_context(|| {
                                format!("cannot publish DSSE sidecar {}", dsse_dest.display())
                            })?;
                    }
                    break;
                }
                Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => {
                    sequence = next_evidence_sequence(&target.directory)?.max(sequence + 1);
                    if suffix == 1000 {
                        bail!(
                            "could not reserve a unique verifier evidence path under {}",
                            target.directory.display()
                        );
                    }
                }
                Err(err) => {
                    return Err(err.error)
                        .with_context(|| format!("cannot publish {}", dest_path.display()));
                }
            }
        }
    }

    if json {
        print_json(&report)?;
    } else {
        println!("verifier `{}`: {:?}", report.suite, report.verdict);
        for check in &report.checks {
            println!(
                "  {:<24} {:<12} {} ms",
                check.id,
                format!("{:?}", check.verdict).to_lowercase(),
                check.duration_ms
            );
            if let Some(note) = &check.note {
                println!("    {note}");
            }
        }
        if let Some(path) = &report.evidence_path {
            println!("evidence: {path}");
        }
    }
    match report.verdict {
        Verdict::Pass => Ok(()),
        Verdict::Fail => bail!("verifier `{}` failed", report.suite),
        Verdict::Inconclusive => bail!("verifier `{}` was inconclusive", report.suite),
    }
}

fn run_check(project_root: &Path, check: &VerifierCheck) -> CheckReport {
    let started = Utc::now();
    let cwd_path = check
        .cwd
        .as_deref()
        .map(|relative| project_root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR)))
        .unwrap_or_else(|| project_root.to_path_buf());
    let cwd = cwd_path
        .strip_prefix(project_root)
        .unwrap_or(&cwd_path)
        .to_string_lossy()
        .replace('\\', "/");
    let cwd = if cwd.is_empty() { ".".to_owned() } else { cwd };
    let mut command = Command::new(&check.run[0]);
    command
        .args(&check.run[1..])
        .current_dir(&cwd_path)
        .env_remove("BASE_SIGNING_KEY")
        .env_remove("BASE_ATTEST_KEY")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match command.group_spawn() {
        Ok(child) => child,
        Err(error) => {
            return CheckReport {
                id: check.id.clone(),
                argv: check.run.clone(),
                cwd,
                verdict: Verdict::Inconclusive,
                exit_code: None,
                duration_ms: (Utc::now() - started).num_milliseconds(),
                stdout_bytes: 0,
                stderr_bytes: 0,
                stdout_sha256: crate::integrity::digest(&[]),
                stderr_sha256: crate::integrity::digest(&[]),
                stdout: check.retain_output.then(String::new),
                stderr: check.retain_output.then(String::new),
                output_retained: check.retain_output,
                output_truncated: false,
                note: Some(format!("could not start command: {error}")),
            };
        }
    };
    let stdout = child.inner().stdout.take().expect("piped stdout");
    let stderr = child.inner().stderr.take().expect("piped stderr");
    let retain_output = check.retain_output;
    let stdout_reader = thread::spawn(move || read_stream(stdout, retain_output));
    let stderr_reader = thread::spawn(move || read_stream(stderr, retain_output));
    let waited = wait_group_timeout(
        &mut child,
        Duration::from_secs(check.timeout_seconds),
        || stdout_reader.is_finished() && stderr_reader.is_finished(),
    );
    let (mut verdict, exit_code, mut note) = match waited {
        Ok(Some(status)) if status.success() => (Verdict::Pass, status.code(), None),
        Ok(Some(status)) => (
            Verdict::Fail,
            status.code(),
            Some(format!("command exited with {status}")),
        ),
        Ok(None) => {
            let kill_note = child
                .kill()
                .and_then(|_| child.wait())
                .map(|_| String::new())
                .unwrap_or_else(|error| format!("; process cleanup failed: {error}"));
            (
                Verdict::Inconclusive,
                None,
                Some(format!(
                    "timed out after {} seconds{kill_note}",
                    check.timeout_seconds
                )),
            )
        }
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            (
                Verdict::Inconclusive,
                None,
                Some(format!("could not wait for command: {error}")),
            )
        }
    };
    if !stdout_reader.is_finished() || !stderr_reader.is_finished() {
        wait_until(Duration::from_secs(1), || {
            stdout_reader.is_finished() && stderr_reader.is_finished()
        });
    }
    let stdout = join_capture(stdout_reader, check.retain_output, "stdout");
    let stderr = join_capture(stderr_reader, check.retain_output, "stderr");
    let mut capture_errors = Vec::new();
    let stdout = stdout.unwrap_or_else(|error| {
        capture_errors.push(error);
        StreamCapture::empty(check.retain_output)
    });
    let stderr = stderr.unwrap_or_else(|error| {
        capture_errors.push(error);
        StreamCapture::empty(check.retain_output)
    });
    if !capture_errors.is_empty() {
        verdict = Verdict::Inconclusive;
        let detail = format!("evidence capture incomplete: {}", capture_errors.join("; "));
        note = Some(match note {
            Some(existing) => format!("{existing}; {detail}"),
            None => detail,
        });
    }
    CheckReport {
        id: check.id.clone(),
        argv: check.run.clone(),
        cwd,
        verdict,
        exit_code,
        duration_ms: (Utc::now() - started).num_milliseconds(),
        stdout_bytes: stdout.bytes,
        stderr_bytes: stderr.bytes,
        stdout_sha256: stdout.sha256,
        stderr_sha256: stderr.sha256,
        stdout: stdout.retained,
        stderr: stderr.retained,
        output_retained: check.retain_output,
        output_truncated: stdout.truncated || stderr.truncated,
        note,
    }
}

fn join_capture(
    reader: thread::JoinHandle<io::Result<StreamCapture>>,
    _retain_output: bool,
    stream: &str,
) -> std::result::Result<StreamCapture, String> {
    if reader.is_finished() {
        reader
            .join()
            .map_err(|_| format!("{stream} reader panicked"))?
            .map_err(|error| format!("cannot read {stream}: {error}"))
    } else {
        // Cleanup has exceeded its grace period. The inconclusive verdict is
        // authoritative; detach instead of hanging the Base process.
        Err(format!("{stream} reader exceeded cleanup deadline"))
    }
}

#[derive(Debug, Default)]
struct StreamCapture {
    bytes: u64,
    sha256: String,
    retained: Option<String>,
    truncated: bool,
}

impl StreamCapture {
    fn empty(retain: bool) -> Self {
        Self {
            bytes: 0,
            sha256: crate::integrity::digest(&[]),
            retained: retain.then(String::new),
            truncated: false,
        }
    }
}

fn read_stream(mut reader: impl Read, retain: bool) -> io::Result<StreamCapture> {
    let mut retained = Vec::new();
    let mut buffer = [0_u8; 8192];
    let mut truncated = false;
    let mut bytes = 0_u64;
    let mut hasher = Sha256::new();
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        bytes = bytes.saturating_add(read as u64);
        hasher.update(&buffer[..read]);
        if retain {
            let remaining = MAX_CAPTURE_BYTES.saturating_sub(retained.len());
            retained.extend_from_slice(&buffer[..read.min(remaining)]);
            truncated |= read > remaining;
        }
    }
    let digest = hasher.finalize();
    let mut sha256 = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(&mut sha256, "{byte:02x}").expect("write to string");
    }
    Ok(StreamCapture {
        bytes,
        sha256,
        retained: retain.then(|| String::from_utf8_lossy(&retained).into_owned()),
        truncated,
    })
}

struct EvidenceTarget {
    directory: PathBuf,
}

fn prepare_evidence_target(project_root: &Path, slug: &str, suite: &str) -> Result<EvidenceTarget> {
    let _ = suite;
    validate_run_slug(slug)?;
    match crate::integrity::probe_relative_path(project_root, &format!(".base/runs/{slug}"))? {
        crate::integrity::RelativePathState::RegularDir => {}
        crate::integrity::RelativePathState::Missing => bail!("no run folder at .base/runs/{slug}"),
        crate::integrity::RelativePathState::LinkOrReparse(link_at) => {
            bail!("run path `{link_at}` traverses a symlink or reparse point");
        }
        crate::integrity::RelativePathState::RegularFile
        | crate::integrity::RelativePathState::Other => {
            bail!("run path `.base/runs/{slug}` is not a directory");
        }
    }
    for sub in [
        format!(".base/runs/{slug}/evidence"),
        format!(".base/runs/{slug}/evidence/verifications"),
    ] {
        match crate::integrity::probe_relative_path(project_root, &sub)? {
            crate::integrity::RelativePathState::Missing
            | crate::integrity::RelativePathState::RegularDir => {}
            crate::integrity::RelativePathState::LinkOrReparse(link_at) => {
                bail!("verifier evidence path `{link_at}` traverses a symlink or reparse point");
            }
            crate::integrity::RelativePathState::RegularFile
            | crate::integrity::RelativePathState::Other => {
                bail!("verifier evidence path `{sub}` is not a directory");
            }
        }
    }
    let directory = project_root
        .join(".base/runs")
        .join(slug)
        .join("evidence/verifications");
    fs::create_dir_all(&directory)
        .with_context(|| format!("cannot create {}", directory.display()))?;
    Ok(EvidenceTarget { directory })
}

fn next_evidence_sequence(directory: &Path) -> Result<u64> {
    let mut max_seq = 0_u64;
    let Ok(entries) = fs::read_dir(directory) else {
        return Ok(1);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = path
            .file_name()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if path.extension().and_then(|e| e.to_str()) != Some("json")
            || file_name.ends_with(".dsse.json")
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::integrity::is_link_or_reparse_point(&meta) || !meta.is_file() {
            continue;
        }
        if let Ok(bytes) = fs::read(&path)
            && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(seq) = val.get("sequence").and_then(serde_json::Value::as_u64)
            && seq < u64::MAX
        {
            max_seq = max_seq.max(seq);
        }
    }
    Ok(max_seq.saturating_add(1))
}

fn build_verify_signing_payload(
    report: &VerifyReport,
    evidence_path: Option<&str>,
    sequence: Option<u64>,
    git_head: Option<&str>,
    suite_sha256: Option<&str>,
) -> Vec<u8> {
    let check_fields: Vec<VerifierCheckSigningFields<'_>> = report
        .checks
        .iter()
        .map(|check| {
            let verdict = match check.verdict {
                Verdict::Pass => "pass",
                Verdict::Fail => "fail",
                Verdict::Inconclusive => "inconclusive",
            };
            VerifierCheckSigningFields {
                id: &check.id,
                verdict,
                exit_code: check.exit_code,
                stdout_sha256: &check.stdout_sha256,
                stderr_sha256: &check.stderr_sha256,
                output_truncated: check.output_truncated,
            }
        })
        .collect();
    let verdict = match report.verdict {
        Verdict::Pass => "pass",
        Verdict::Fail => "fail",
        Verdict::Inconclusive => "inconclusive",
    };
    canonical_verifier_signing_payload(&VerifierSigningFields {
        suite: &report.suite,
        verdict,
        started_at: &report.started_at,
        finished_at: &report.finished_at,
        evidence_path,
        sequence,
        git_head,
        suite_sha256,
        checks: &check_fields,
    })
}

fn sign_verify_report(
    key: &[u8],
    report: &VerifyReport,
    evidence_path: Option<&str>,
    sequence: Option<u64>,
    git_head: Option<&str>,
    suite_sha256: Option<&str>,
) -> String {
    let payload =
        build_verify_signing_payload(report, evidence_path, sequence, git_head, suite_sha256);
    hmac_sha256_hex(key, &payload)
}

pub(crate) fn parse_verifier_finished_at(finished_at: &str) -> Result<i64> {
    let dt = chrono::DateTime::parse_from_rfc3339(finished_at)
        .ok()
        .ok_or_else(|| {
            anyhow::anyhow!("missing or invalid finished_at timestamp `{finished_at}`")
        })?;
    let max_allowed = Utc::now() + chrono::Duration::minutes(FUTURE_CLOCK_SKEW_MINUTES);
    if dt.with_timezone(&Utc) > max_allowed {
        bail!(
            "finished_at timestamp `{finished_at}` is unreasonably in the future (> {FUTURE_CLOCK_SKEW_MINUTES}m clock skew)"
        );
    }
    dt.timestamp_nanos_opt().ok_or_else(|| {
        anyhow::anyhow!("finished_at timestamp `{finished_at}` is outside representable range")
    })
}

pub(crate) fn verify_evidence_signature_value(
    value: &serde_json::Value,
    expected_evidence_path: &str,
    signing_key: Option<&[u8]>,
    trusted_keys: &[crate::attest::TrustedKey],
    require_signed: bool,
) -> std::result::Result<&'static str, String> {
    let sig = value.get("signature").and_then(serde_json::Value::as_str);
    let alg = value
        .get("signature_alg")
        .and_then(serde_json::Value::as_str);
    if sig.is_none() && alg.is_none() {
        return if require_signed {
            Err("verifier receipt is unsigned (--require-signed is active)".to_owned())
        } else {
            Ok("unsigned")
        };
    }
    let evidence_path = value
        .get("evidence_path")
        .and_then(serde_json::Value::as_str);
    if evidence_path != Some(expected_evidence_path) {
        return Err(format!(
            "signed verifier receipt evidence_path `{}` does not match `{expected_evidence_path}` (possible cross-run replay)",
            evidence_path.unwrap_or("<missing>")
        ));
    }

    let suite = value
        .get("suite")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let verdict = value
        .get("verdict")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let started_at = value
        .get("started_at")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let finished_at = value
        .get("finished_at")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let sequence = value.get("sequence").and_then(serde_json::Value::as_u64);
    let git_head = value.get("git_head").and_then(serde_json::Value::as_str);
    let suite_sha256 = value
        .get("suite_sha256")
        .and_then(serde_json::Value::as_str);
    let checks_raw = value
        .get("checks")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "signed verifier receipt is missing checks array".to_owned())?;
    let mut checks_buf = Vec::with_capacity(checks_raw.len());
    for c in checks_raw {
        checks_buf.push(VerifierCheckSigningFields {
            id: c
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
            verdict: c
                .get("verdict")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
            exit_code: c
                .get("exit_code")
                .and_then(serde_json::Value::as_i64)
                .and_then(|v| i32::try_from(v).ok()),
            stdout_sha256: c
                .get("stdout_sha256")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
            stderr_sha256: c
                .get("stderr_sha256")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
            output_truncated: c
                .get("output_truncated")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        });
    }
    let payload = canonical_verifier_signing_payload(&VerifierSigningFields {
        suite,
        verdict,
        started_at,
        finished_at,
        evidence_path,
        sequence,
        git_head,
        suite_sha256,
        checks: &checks_buf,
    });

    match alg {
        Some("ed25519-dsse") => {
            let Some(sig_b64) = sig.filter(|s| !s.trim().is_empty()) else {
                return Err("verifier receipt has malformed Ed25519 signature metadata".to_owned());
            };
            if trusted_keys.is_empty() {
                return Err(
                    "Ed25519-signed verifier receipt could not be verified without `--public-key` or `[trust].trusted-keys`"
                        .to_owned(),
                );
            }
            let signer_key_id = value
                .get("signer_key_id")
                .and_then(serde_json::Value::as_str);
            crate::attest::verify_ed25519_bytes(&payload, sig_b64, signer_key_id, trusted_keys)?;
            Ok("verified")
        }
        Some("hmac-sha256") => {
            if !sig.is_some_and(is_sha256) {
                return Err("verifier receipt has malformed signature metadata".to_owned());
            }
            let Some(key) = signing_key else {
                return Err(
                    "signed verifier receipt could not be verified without `--key-file` or `BASE_SIGNING_KEY`"
                        .to_owned(),
                );
            };
            let expected = hmac_sha256_hex(key, &payload);
            if constant_time_eq(sig.expect("checked").as_bytes(), expected.as_bytes()) {
                Ok("verified")
            } else {
                Err("verifier receipt HMAC-SHA256 signature verification failed".to_owned())
            }
        }
        _ => Err("verifier receipt has malformed signature metadata".to_owned()),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct VerifierEvidenceMatch {
    pub path: String,
    pub sha256: String,
}

pub(crate) fn git_repo_is_shallow(project_root: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["rev-parse", "--is-shallow-repository"])
        .output()
        .ok()
        .is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
}

pub(crate) fn git_head_reachable(project_root: &Path, git_head: &str) -> bool {
    if !(7..=64).contains(&git_head.len()) || !git_head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["cat-file", "-e", &format!("{git_head}^{{commit}}")])
        .output()
        .ok()
        .is_some_and(|o| o.status.success())
}

pub(crate) fn latest_passing_verifier_evidence_with_key_file(
    project_root: &Path,
    run_slug: &str,
    suite: &str,
    key_file: Option<&Path>,
) -> Result<VerifierEvidenceMatch> {
    let config = crate::config::Config::load(project_root).ok();
    let mut trusted_keys = config
        .as_ref()
        .and_then(|cfg| {
            crate::attest::load_project_trusted_keys(project_root, &cfg.trust.trusted_keys, &[])
                .ok()
        })
        .unwrap_or_default();
    let (signing_key, ed_loaded) =
        if let Ok(Some(sk)) = crate::attest::try_load_ed25519_secret_key(key_file) {
            let vk = sk.verifying_key();
            trusted_keys.push(crate::attest::TrustedKey {
                key_id: crate::attest::key_id_for_verifying_key(&vk),
                label: None,
                verifying_key: vk,
            });
            (None, true)
        } else {
            (load_signing_key(key_file)?, false)
        };
    let require_signed = signing_key.is_some()
        || ed_loaded
        || config
            .as_ref()
            .is_some_and(|cfg| cfg.trust.require_verifier_signature);
    latest_passing_verifier_evidence_checked(
        project_root,
        run_slug,
        suite,
        signing_key.as_deref(),
        &trusted_keys,
        require_signed,
    )
}

pub(crate) fn latest_passing_verifier_evidence_checked(
    project_root: &Path,
    run_slug: &str,
    suite: &str,
    signing_key: Option<&[u8]>,
    trusted_keys: &[crate::attest::TrustedKey],
    require_signed: bool,
) -> Result<VerifierEvidenceMatch> {
    validate_run_slug(run_slug)?;
    crate::config::validate_id(suite, "verifier suite")?;

    let verif_rel = format!(".base/runs/{run_slug}/evidence/verifications");
    match crate::integrity::probe_relative_path(project_root, &verif_rel)? {
        crate::integrity::RelativePathState::RegularDir => {}
        crate::integrity::RelativePathState::Missing => {
            bail!(
                "no verifier evidence for `{suite}` in `.base/runs/{run_slug}`; run `base verify {suite} --run {run_slug}` first"
            );
        }
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("verifier evidence directory `{at}` traverses a symlink or reparse point");
        }
        crate::integrity::RelativePathState::RegularFile
        | crate::integrity::RelativePathState::Other => {
            bail!("verifier evidence path `{verif_rel}` is not a directory");
        }
    }

    let verif_dir = project_root
        .join(".base/runs")
        .join(run_slug)
        .join("evidence/verifications");
    let mut entries: Vec<_> = fs::read_dir(&verif_dir)
        .with_context(|| format!("cannot read {}", verif_dir.display()))?
        .filter_map(|e| e.ok())
        .collect();
    entries.sort_by_key(|e| e.file_name());

    struct Candidate {
        sequence: u64,
        ts_nanos: i64,
        finished_at: String,
        rel: String,
        verdict: String,
        checks_passed: usize,
        checks_total: usize,
        sha256: String,
        malformed_reason: Option<String>,
    }

    let file_prefix = format!("{suite}-");
    let mut candidates = Vec::new();
    for entry in entries {
        let path = entry.path();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json")
            || file_name.ends_with(".dsse.json")
        {
            continue;
        }
        let rel = path
            .strip_prefix(project_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let Some(bytes) = crate::integrity::read_safe_relative_file(project_root, &rel)? else {
            bail!("verifier evidence `{rel}` traverses a symlink or is not a regular file");
        };
        let value: serde_json::Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(err) => {
                if file_name.starts_with(&file_prefix) {
                    candidates.push(Candidate {
                        sequence: u64::MAX,
                        ts_nanos: i64::MAX,
                        finished_at: String::new(),
                        rel,
                        verdict: "malformed".to_owned(),
                        checks_passed: 0,
                        checks_total: 0,
                        sha256: crate::integrity::digest(&bytes),
                        malformed_reason: Some(format!("malformed JSON: {err}")),
                    });
                }
                continue;
            }
        };
        match value.get("suite").and_then(serde_json::Value::as_str) {
            Some(s) if s == suite => {}
            Some(other) if !other.is_empty() && file_name.starts_with(&format!("{other}-")) => {
                continue;
            }
            _ => {
                if file_name.starts_with(&file_prefix) {
                    candidates.push(Candidate {
                        sequence: u64::MAX,
                        ts_nanos: i64::MAX,
                        finished_at: String::new(),
                        rel,
                        verdict: "malformed".to_owned(),
                        checks_passed: 0,
                        checks_total: 0,
                        sha256: crate::integrity::digest(&bytes),
                        malformed_reason: Some(format!(
                            "verifier file matches `{file_prefix}*` but lacks matching `suite: \"{suite}\"`"
                        )),
                    });
                }
                continue;
            }
        }
        let verdict = value
            .get("verdict")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("malformed")
            .to_owned();
        let finished_at = value
            .get("finished_at")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let sequence = value
            .get("sequence")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let checks = value.get("checks").and_then(serde_json::Value::as_array);
        let parsed_ts = parse_verifier_finished_at(&finished_at);
        let sig_check = verify_evidence_signature_value(
            &value,
            &rel,
            signing_key,
            trusted_keys,
            require_signed,
        );
        let git_head_err = if let Some(head) =
            value.get("git_head").and_then(serde_json::Value::as_str)
            && project_root.join(".git").exists()
            && !git_repo_is_shallow(project_root)
            && !git_head_reachable(project_root, head)
        {
            Some(format!(
                "verifier evidence `{rel}` references unreachable git_head `{head}` (possible cross-repository replay)"
            ))
        } else {
            None
        };
        let (checks_passed, checks_total, ts_nanos, malformed_reason) =
            match (checks, parsed_ts, sig_check, git_head_err) {
                (_, _, _, Some(head_err)) => (0, 0, i64::MAX, Some(head_err)),
                (Some(list), Ok(ts), Ok(_), None) => (
                    list.iter()
                        .filter(|c| {
                            c.get("verdict").and_then(serde_json::Value::as_str) == Some("pass")
                        })
                        .count(),
                    list.len(),
                    ts,
                    None,
                ),
                (None, _, _, None) => (
                    0,
                    0,
                    i64::MAX,
                    Some("missing checks array in verifier report".to_owned()),
                ),
                (Some(_), Err(err), _, None) => (0, 0, i64::MAX, Some(err.to_string())),
                (Some(_), Ok(_), Err(sig_err), None) => (0, 0, i64::MAX, Some(sig_err)),
            };
        candidates.push(Candidate {
            sequence,
            ts_nanos,
            finished_at,
            rel,
            verdict,
            checks_passed,
            checks_total,
            sha256: crate::integrity::digest(&bytes),
            malformed_reason,
        });
    }

    if candidates.is_empty() {
        bail!(
            "no passing verifier evidence for `{suite}` in `.base/runs/{run_slug}`; run `base verify {suite} --run {run_slug}` first"
        );
    }

    candidates.sort_by(|a, b| {
        b.sequence
            .cmp(&a.sequence)
            .then_with(|| b.ts_nanos.cmp(&a.ts_nanos))
            .then_with(|| b.finished_at.cmp(&a.finished_at))
            .then_with(|| b.rel.cmp(&a.rel))
    });
    let latest = candidates.into_iter().next().expect("checked non-empty");
    if let Some(reason) = latest.malformed_reason {
        bail!(
            "latest verifier evidence for `{suite}` at `{}` is invalid: {reason}",
            latest.rel
        );
    }
    if !latest.verdict.eq_ignore_ascii_case("pass")
        || latest.checks_total == 0
        || latest.checks_passed != latest.checks_total
    {
        bail!(
            "latest verifier evidence for `{suite}` at `{}` did not pass (verdict `{}`, {}/{} checks passed)",
            latest.rel,
            latest.verdict,
            latest.checks_passed,
            latest.checks_total
        );
    }

    Ok(VerifierEvidenceMatch {
        path: latest.rel,
        sha256: latest.sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingReader {
        emitted: bool,
    }

    impl Read for FailingReader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.emitted {
                return Err(io::Error::other("simulated pipe failure"));
            }
            self.emitted = true;
            buffer[..7].copy_from_slice(b"partial");
            Ok(7)
        }
    }

    #[test]
    fn stream_read_failures_never_produce_partial_passing_evidence() {
        let error = read_stream(FailingReader { emitted: false }, false).unwrap_err();
        assert!(error.to_string().contains("simulated pipe failure"));
    }
}
