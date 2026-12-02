use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use serde_json::Value;

use crate::cli::LogArgs;
use crate::config::{Config, Gate, GateKind};
use crate::integrity::{
    ApprovalSigningFields, canonical_approval_signing_payload, constant_time_eq, digest,
    generated_digest, hmac_sha256_hex, is_link_or_reparse_point, is_sha256, load_signing_key,
    read_safe_relative_file, validate_relative_path,
};

use super::sync::synchronize;
use super::work::{WorkSummary, load_work_summaries};
use super::{escape_html, print_json, validate_run_slug, write_output_file};

#[derive(Debug, Serialize)]
struct RunReport {
    slug: String,
    directory: String,
    files: Vec<String>,
    history: Vec<Value>,
}

#[derive(Debug, Serialize)]
struct GateSummary {
    id: String,
    kind: String,
    description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    require_verifier: Option<String>,
}

#[derive(Debug, Serialize)]
struct PackIntegrity {
    id: String,
    version: String,
    file_count: usize,
    status: String,
    mismatched_files: Vec<String>,
}

#[derive(Debug, Serialize)]
struct SurfaceIntegrity {
    total: usize,
    clean: usize,
    drifted: usize,
    missing: usize,
    drifted_paths: Vec<String>,
    missing_paths: Vec<String>,
}

#[derive(Debug, Serialize)]
struct WorkAuditItem {
    id: String,
    title: String,
    status: String,
    verdict: String,
    created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    run: Option<String>,
    path: String,
    sha256: String,
}

#[derive(Debug, Serialize)]
struct WorkAuditSummary {
    total: usize,
    todo: usize,
    doing: usize,
    review: usize,
    done_pass: usize,
    done_fail: usize,
    items: Vec<WorkAuditItem>,
}

#[derive(Debug, Serialize)]
struct ApprovalAuditRecord {
    run: String,
    gate: String,
    verdict: String,
    by: String,
    at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    required_verifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    git_head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature_alg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signer_key_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    binding_status: String,
    signature_status: String,
    path: String,
    sha256: String,
    #[serde(skip)]
    non_canonical_lines: bool,
    #[serde(skip)]
    empty_note: bool,
}

#[derive(Debug, Serialize)]
struct SignatureAuditSummary {
    key_configured: bool,
    require_signed: bool,
    total: usize,
    verified: usize,
    unsigned: usize,
    unverified_no_key: usize,
    invalid: usize,
}

#[derive(Debug, Serialize)]
struct VerifierAuditRecord {
    run: String,
    suite: String,
    verdict: String,
    started_at: String,
    finished_at: String,
    checks_total: usize,
    checks_passed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    git_head: Option<String>,
    signature_status: String,
    path: String,
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
struct EvidenceDigest {
    path: String,
    sha256: String,
}

#[derive(Debug, Serialize)]
struct AuditPacket {
    generated_at: String,
    base_version: String,
    repository: String,
    scope: String,
    posture: String,
    posture_notes: Vec<String>,
    default_branch: String,
    targets: Vec<String>,
    gates: Vec<GateSummary>,
    packs: Vec<PackIntegrity>,
    generated_surfaces: SurfaceIntegrity,
    work_summary: WorkAuditSummary,
    signature_summary: SignatureAuditSummary,
    approvals: Vec<ApprovalAuditRecord>,
    pending_approvals: Vec<String>,
    verifiers: Vec<VerifierAuditRecord>,
    history_entries: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_sha256: Option<String>,
    history: Vec<Value>,
    root_digest: String,
    manifest: Vec<EvidenceDigest>,
}

pub fn run(project_root: &Path, args: LogArgs, json: bool) -> Result<()> {
    if !args.verify && args.export.is_none() && (args.key_file.is_some() || args.require_signed) {
        bail!("--key-file and --require-signed require `--verify` or `--export`");
    }
    let history = load_history(project_root)?;
    if args.export.is_some() || args.verify {
        return run_audit(project_root, &args, history, json);
    }
    match args.slug {
        None => list(history, json),
        Some(slug) => show(project_root, &slug, history, json),
    }
}

fn run_audit(project_root: &Path, args: &LogArgs, history: Vec<Value>, json: bool) -> Result<()> {
    let signing_key = load_signing_key(args.key_file.as_deref())?;
    let packet = build_audit_packet(
        project_root,
        args.slug.as_deref(),
        history,
        signing_key.as_deref(),
        &args.public_keys,
        args.require_signed || args.key_file.is_some() || !args.public_keys.is_empty(),
    )?;

    if let Some(export_path) = &args.export {
        let content = if is_json_path(export_path) {
            serde_json::to_string_pretty(&packet)?
        } else if is_html_path(export_path) {
            render_audit_html(&packet)
        } else {
            render_audit_markdown(&packet)
        };
        write_output_file(export_path, &content)?;
    }

    if json {
        print_json(&packet)?;
    } else {
        if let Some(export_path) = &args.export {
            println!("audit packet: {}", export_path.display());
        }
        println!("posture: {}", packet.posture);
        println!("root_digest: {}", packet.root_digest);
        println!(
            "evidence: {} packs, {}/{} clean surfaces, {} work items, {} approvals ({} verified sigs, {} pending), {} verifiers, {} manifest files",
            packet.packs.len(),
            packet.generated_surfaces.clean,
            packet.generated_surfaces.total,
            packet.work_summary.total,
            packet.approvals.len(),
            packet.signature_summary.verified,
            packet.pending_approvals.len(),
            packet.verifiers.len(),
            packet.manifest.len()
        );
        if args.verify && packet.posture != "verified" {
            for note in &packet.posture_notes {
                eprintln!("audit issue: {note}");
            }
        }
    }

    if args.verify && packet.posture != "verified" {
        bail!(
            "audit verification failed (posture: {}): {}",
            packet.posture,
            packet.posture_notes.join("; ")
        );
    }
    Ok(())
}

fn build_audit_packet(
    project_root: &Path,
    slug: Option<&str>,
    history: Vec<Value>,
    signing_key: Option<&[u8]>,
    public_keys: &[String],
    require_signed: bool,
) -> Result<AuditPacket> {
    let config = Config::load(project_root)?;
    let trusted_keys = crate::attest::load_project_trusted_keys(
        project_root,
        &config.trust.trusted_keys,
        public_keys,
    )?;
    let effective_require_signed = require_signed || config.trust.require_verifier_signature;
    let mut manifest_map: BTreeMap<String, String> = BTreeMap::new();
    let mut posture_notes = Vec::new();

    let dot_base = project_root.join(".base");
    if fs::symlink_metadata(&dot_base).is_ok_and(|m| is_link_or_reparse_point(&m)) {
        posture_notes.push(".base directory traverses a symlink or reparse point".to_owned());
    }

    if let Some(bytes) = read_safe_relative_file(project_root, ".base/base.toml")? {
        manifest_map.insert(".base/base.toml".to_owned(), digest(&bytes));
    } else {
        posture_notes
            .push(".base/base.toml is missing or traverses a symlink/reparse point".to_owned());
    }
    if let Some(bytes) = read_safe_relative_file(project_root, ".base/base.lock")? {
        manifest_map.insert(".base/base.lock".to_owned(), digest(&bytes));
    } else if config.version == crate::config::CONFIG_SCHEMA_V3 {
        posture_notes
            .push(".base/base.lock is missing or traverses a symlink/reparse point".to_owned());
    }

    hash_tree(
        project_root,
        ".base/canon",
        &mut manifest_map,
        &mut posture_notes,
    )?;
    hash_tree(
        project_root,
        ".base/native",
        &mut manifest_map,
        &mut posture_notes,
    )?;

    let history_path = project_root.join(".base/history.jsonl");
    let history_sha256 =
        if let Some(bytes) = read_safe_relative_file(project_root, ".base/history.jsonl")? {
            let sum = digest(&bytes);
            manifest_map.insert(".base/history.jsonl".to_owned(), sum.clone());
            Some(sum)
        } else {
            if fs::symlink_metadata(&history_path).is_ok() {
                posture_notes.push(
                    ".base/history.jsonl traverses a symlink or is not a regular file".to_owned(),
                );
            }
            None
        };

    let scoped_slug = match slug {
        Some(s) => {
            let dir = resolve_run_directory(project_root, s)?;
            let name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .context("run directory has no valid name")?
                .to_owned();
            Some((name, dir))
        }
        None => None,
    };

    let packs = verify_packs(project_root, &config, &mut manifest_map)?;
    let generated_surfaces = verify_generated_surfaces(project_root, &config)?;
    let work_summary = collect_work_audit(project_root, &mut manifest_map, &mut posture_notes)?;

    // Check canon composition + rendered output match against on-disk surfaces.
    match synchronize(project_root, true, false) {
        Ok(report) if !report.drift.is_empty() => {
            posture_notes.push(format!(
                "canonical output drift detected for {} path(s): {}",
                report.drift.len(),
                report.drift.join(", ")
            ));
        }
        Ok(_) => {}
        Err(err) => {
            posture_notes.push(format!("canon/sync verification failed: {err}"));
        }
    }

    let run_dirs: Vec<(String, PathBuf)> = match &scoped_slug {
        Some((name, dir)) => vec![(name.clone(), dir.clone())],
        None => collect_all_run_dirs(project_root, &mut posture_notes)?,
    };
    let verify_opts = ApprovalVerifyOpts {
        signing_key,
        trusted_keys: &trusted_keys,
        require_signed: effective_require_signed,
    };
    let artifacts = collect_run_artifacts(
        project_root,
        &run_dirs,
        &config.gates,
        verify_opts,
        &mut manifest_map,
        &mut posture_notes,
    )?;
    let mut approvals = artifacts.approvals;
    let pending_approvals = artifacts.pending_requests;
    let verifiers = artifacts.verifiers;

    verify_approvals(
        project_root,
        &config.gates,
        &mut approvals,
        &verifiers,
        &artifacts.request_digests,
        verify_opts,
        &mut posture_notes,
    );

    let scoped_history: Vec<Value> = match &scoped_slug {
        Some((dir_name, _)) => {
            let target_slug = slug.unwrap_or(dir_name);
            history
                .into_iter()
                .filter(|entry| {
                    entry
                        .get("slug")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v == target_slug || v == dir_name)
                })
                .collect()
        }
        None => history,
    };

    for pack in &packs {
        if pack.status != "verified" {
            posture_notes.push(format!(
                "pack `{}` v{} integrity check failed ({})",
                pack.id,
                pack.version,
                pack.mismatched_files.join(", ")
            ));
        }
    }
    if !config.targets.is_empty() && generated_surfaces.total == 0 {
        posture_notes.push(
            "no generated harness surfaces recorded in .base/base.toml; run `base sync`".to_owned(),
        );
    }
    if generated_surfaces.drifted > 0 || generated_surfaces.missing > 0 {
        posture_notes.push(format!(
            "{} drifted and {} missing generated harness surface(s); run `base sync --check`",
            generated_surfaces.drifted, generated_surfaces.missing
        ));
    }
    if !pending_approvals.is_empty() {
        posture_notes.push(format!(
            "{} pending approval request(s) awaiting verdict: {}",
            pending_approvals.len(),
            pending_approvals.join(", ")
        ));
    }
    for approval in &approvals {
        if approval.verdict.eq_ignore_ascii_case("denied") {
            posture_notes.push(format!(
                "stage-approval gate `{}` on run `{}` was denied by `{}`",
                approval.gate, approval.run, approval.by
            ));
        } else if !approval.verdict.eq_ignore_ascii_case("approved") {
            posture_notes.push(format!(
                "approval artifact `{}` has missing or malformed verdict `{}`",
                approval.path, approval.verdict
            ));
        }
    }
    let failed_verifiers: Vec<&VerifierAuditRecord> = verifiers
        .iter()
        .filter(|v| !v.verdict.eq_ignore_ascii_case("pass"))
        .collect();
    if !failed_verifiers.is_empty() {
        posture_notes.push(format!(
            "{} verifier evidence record(s) did not pass",
            failed_verifiers.len()
        ));
    }
    if work_summary.done_fail > 0 {
        posture_notes.push(format!(
            "{} work item(s) closed with `fail` verdict",
            work_summary.done_fail
        ));
    }

    let signature_summary = SignatureAuditSummary {
        key_configured: signing_key.is_some() || !trusted_keys.is_empty(),
        require_signed: effective_require_signed,
        total: approvals.len(),
        verified: approvals
            .iter()
            .filter(|a| a.signature_status == "verified")
            .count(),
        unsigned: approvals
            .iter()
            .filter(|a| a.signature_status == "unsigned")
            .count(),
        unverified_no_key: approvals
            .iter()
            .filter(|a| a.signature_status == "unverified-no-key")
            .count(),
        invalid: approvals
            .iter()
            .filter(|a| a.signature_status == "invalid")
            .count(),
    };

    let posture = if posture_notes.is_empty() {
        posture_notes.push(
            "All canonical sources, vendored packs, generated harness surfaces, stage-approval gates, work verdicts, and verifier receipts verified."
                .to_owned(),
        );
        "verified".to_owned()
    } else {
        "attention-required".to_owned()
    };

    let manifest: Vec<EvidenceDigest> = manifest_map
        .into_iter()
        .map(|(path, sha256)| EvidenceDigest { path, sha256 })
        .collect();
    let mut canonical_manifest = String::new();
    for entry in &manifest {
        let _ = writeln!(canonical_manifest, "{}:{}", entry.path, entry.sha256);
    }
    let root_digest = digest(canonical_manifest.as_bytes());

    Ok(AuditPacket {
        generated_at: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
        base_version: env!("CARGO_PKG_VERSION").to_owned(),
        repository: project_root
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| project_root.to_string_lossy().replace('\\', "/")),
        scope: match &scoped_slug {
            Some((dir_name, _)) => format!("run:{dir_name}"),
            None => "repository".to_owned(),
        },
        posture,
        posture_notes,
        default_branch: config.default_branch.clone(),
        targets: config.targets.iter().map(ToString::to_string).collect(),
        gates: config
            .gates
            .iter()
            .map(|g| GateSummary {
                id: g.id.clone(),
                kind: g.kind.to_string(),
                description: g.description.clone(),
                require_verifier: g.require_verifier.clone(),
            })
            .collect(),
        packs,
        generated_surfaces,
        work_summary,
        signature_summary,
        approvals,
        pending_approvals,
        verifiers,
        history_entries: scoped_history.len(),
        history_sha256,
        history: scoped_history,
        root_digest,
        manifest,
    })
}

fn hash_tree(
    project_root: &Path,
    subdir_rel: &str,
    manifest: &mut BTreeMap<String, String>,
    posture_notes: &mut Vec<String>,
) -> Result<()> {
    let dir = project_root.join(subdir_rel);
    let meta = match fs::symlink_metadata(&dir) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).with_context(|| format!("cannot stat {}", dir.display())),
    };
    if is_link_or_reparse_point(&meta) {
        posture_notes.push(format!(
            "`{subdir_rel}` traverses a symlink or reparse point"
        ));
        return Ok(());
    }
    if !meta.is_dir() {
        return Ok(());
    }
    let mut files = Vec::new();
    collect_files_no_links(&dir, project_root, &mut files, posture_notes)?;
    for path in files {
        let rel = path
            .strip_prefix(project_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(bytes) = read_safe_relative_file(project_root, &rel)? {
            manifest.insert(rel, digest(&bytes));
        }
    }
    Ok(())
}

fn collect_files_no_links(
    dir: &Path,
    project_root: &Path,
    files: &mut Vec<PathBuf>,
    link_notes: &mut Vec<String>,
) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .with_context(|| format!("cannot read {}", dir.display()))?
        .filter_map(|e| e.ok())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let rel = path
            .strip_prefix(project_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) => {
                return Err(err).with_context(|| format!("cannot stat {}", path.display()));
            }
        };
        if is_link_or_reparse_point(&meta) {
            link_notes.push(format!("`{rel}` traverses a symlink or reparse point"));
            continue;
        }
        if meta.is_dir() {
            collect_files_no_links(&path, project_root, files, link_notes)?;
        } else if meta.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

fn is_json_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
}

fn is_html_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

fn verify_packs(
    project_root: &Path,
    config: &Config,
    manifest: &mut BTreeMap<String, String>,
) -> Result<Vec<PackIntegrity>> {
    let mut out = Vec::with_capacity(config.packs.len());
    for pack in &config.packs {
        let mut mismatched = Vec::new();
        let pack_root = project_root.join(".base/packs").join(&pack.id);
        let mut disk_files = BTreeSet::new();

        if let Ok(meta) = fs::symlink_metadata(&pack_root) {
            if is_link_or_reparse_point(&meta) || !meta.is_dir() {
                mismatched.push(format!("link-or-invalid-dir .base/packs/{}", pack.id));
            } else {
                let mut files = Vec::new();
                let mut link_notes = Vec::new();
                collect_files_no_links(&pack_root, &pack_root, &mut files, &mut link_notes)?;
                for note in link_notes {
                    mismatched.push(note);
                }
                for path in files {
                    let rel_inside = path
                        .strip_prefix(&pack_root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    disk_files.insert(rel_inside.clone());
                    if !pack.files.contains_key(&rel_inside) {
                        mismatched.push(format!("untracked {rel_inside}"));
                    }
                }
            }
        }

        for (rel, expected) in &pack.files {
            if validate_relative_path(rel, "pack file path").is_err() {
                mismatched.push(format!("unsafe-path {rel}"));
                continue;
            }
            let disk_rel = format!(".base/packs/{}/{rel}", pack.id);
            match read_safe_relative_file(project_root, &disk_rel)? {
                Some(bytes) => {
                    let actual = digest(&bytes);
                    manifest.insert(disk_rel, actual.clone());
                    if &actual != expected {
                        mismatched.push(format!("changed {rel}"));
                    }
                }
                None => {
                    if !disk_files.contains(rel) {
                        mismatched.push(format!("missing {rel}"));
                    } else {
                        mismatched.push(format!("symlink {rel}"));
                    }
                }
            }
        }

        if let Err(err) = crate::pack::verify_installed(project_root, pack)
            && mismatched.is_empty()
        {
            mismatched.push(err.to_string());
        }

        mismatched.sort();
        mismatched.dedup();
        let status = if mismatched.is_empty() {
            "verified"
        } else {
            "tampered"
        };
        out.push(PackIntegrity {
            id: pack.id.clone(),
            version: pack.version.clone(),
            file_count: pack.files.len(),
            status: status.to_owned(),
            mismatched_files: mismatched,
        });
    }
    Ok(out)
}

fn verify_generated_surfaces(project_root: &Path, config: &Config) -> Result<SurfaceIntegrity> {
    let mut clean = 0usize;
    let mut drifted_paths = Vec::new();
    let mut missing_paths = Vec::new();

    for (rel, expected) in &config.generated {
        if validate_relative_path(rel, "generated path").is_err() {
            drifted_paths.push(rel.clone());
            continue;
        }
        let disk_path = project_root.join(rel);
        let exists_on_disk = fs::symlink_metadata(&disk_path).is_ok();
        match read_safe_relative_file(project_root, rel)? {
            Some(bytes) => {
                let actual = generated_digest(&bytes);
                if &actual == expected {
                    clean += 1;
                } else {
                    drifted_paths.push(rel.clone());
                }
            }
            None => {
                if exists_on_disk {
                    drifted_paths.push(rel.clone());
                } else {
                    missing_paths.push(rel.clone());
                }
            }
        }
    }

    Ok(SurfaceIntegrity {
        total: config.generated.len(),
        clean,
        drifted: drifted_paths.len(),
        missing: missing_paths.len(),
        drifted_paths,
        missing_paths,
    })
}

fn collect_work_audit(
    project_root: &Path,
    manifest: &mut BTreeMap<String, String>,
    posture_notes: &mut Vec<String>,
) -> Result<WorkAuditSummary> {
    let summaries: Vec<WorkSummary> = load_work_summaries(project_root)?;
    let mut todo = 0usize;
    let mut doing = 0usize;
    let mut review = 0usize;
    let mut done_pass = 0usize;
    let mut done_fail = 0usize;
    let mut items = Vec::with_capacity(summaries.len());

    for item in summaries {
        match (item.status, item.verdict) {
            (crate::cli::WorkStatus::Todo, _) => todo += 1,
            (crate::cli::WorkStatus::Doing, _) => doing += 1,
            (crate::cli::WorkStatus::Review, _) => review += 1,
            (crate::cli::WorkStatus::Done, crate::cli::WorkVerdict::Pass) => done_pass += 1,
            (crate::cli::WorkStatus::Done, crate::cli::WorkVerdict::Fail) => done_fail += 1,
            (crate::cli::WorkStatus::Done, crate::cli::WorkVerdict::Pending) => {}
        }
        let sha256 = read_safe_relative_file(project_root, &item.path)?
            .map(|bytes| {
                let h = digest(&bytes);
                manifest.insert(item.path.clone(), h.clone());
                h
            })
            .unwrap_or_default();
        if sha256.is_empty() {
            posture_notes.push(format!(
                "work item `{}` could not be verified as a safe regular file",
                item.path
            ));
        }
        if let Some(res_rel) = &item.reservation_path {
            if let Some(bytes) = read_safe_relative_file(project_root, res_rel)? {
                manifest.insert(res_rel.clone(), digest(&bytes));
            } else {
                posture_notes.push(format!(
                    "work-item reservation `{res_rel}` is missing or traverses a symlink"
                ));
            }
        }
        items.push(WorkAuditItem {
            id: item.id,
            title: item.title,
            status: item.status.to_string(),
            verdict: item.verdict.to_string(),
            created: item.created,
            run: item.run,
            path: item.path,
            sha256,
        });
    }

    Ok(WorkAuditSummary {
        total: items.len(),
        todo,
        doing,
        review,
        done_pass,
        done_fail,
        items,
    })
}

fn collect_all_run_dirs(
    project_root: &Path,
    posture_notes: &mut Vec<String>,
) -> Result<Vec<(String, PathBuf)>> {
    let runs_root = project_root.join(".base/runs");
    let meta = match fs::symlink_metadata(&runs_root) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(err).with_context(|| format!("cannot stat {}", runs_root.display()));
        }
    };
    if is_link_or_reparse_point(&meta) {
        posture_notes.push(".base/runs traverses a symlink or reparse point".to_owned());
        return Ok(Vec::new());
    }
    if !meta.is_dir() {
        return Ok(Vec::new());
    }
    let mut dirs = Vec::new();
    for entry in fs::read_dir(&runs_root)? {
        let entry = entry?;
        let path = entry.path();
        let entry_meta = fs::symlink_metadata(&path)
            .with_context(|| format!("cannot stat {}", path.display()))?;
        if is_link_or_reparse_point(&entry_meta) {
            let name = entry.file_name().to_string_lossy().into_owned();
            posture_notes.push(format!(
                "`.base/runs/{name}` traverses a symlink or reparse point"
            ));
            continue;
        }
        if !entry_meta.is_dir() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str() {
            dirs.push((name.to_owned(), path));
        }
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(dirs)
}

struct RunArtifactsCollection {
    approvals: Vec<ApprovalAuditRecord>,
    pending_requests: Vec<String>,
    verifiers: Vec<VerifierAuditRecord>,
    request_digests: BTreeMap<String, String>,
}

fn collect_run_artifacts(
    project_root: &Path,
    run_dirs: &[(String, PathBuf)],
    gates: &[Gate],
    opts: ApprovalVerifyOpts<'_>,
    manifest: &mut BTreeMap<String, String>,
    posture_notes: &mut Vec<String>,
) -> Result<RunArtifactsCollection> {
    let ApprovalVerifyOpts {
        signing_key,
        trusted_keys,
        require_signed,
    } = opts;
    let mut approvals = Vec::new();
    let mut pending_requests = Vec::new();
    let mut verifiers = Vec::new();
    let mut request_digests: BTreeMap<String, String> = BTreeMap::new();
    let mut resolved_paths: BTreeSet<String> = BTreeSet::new();
    let mut seen_approval_paths: BTreeSet<String> = BTreeSet::new();
    let mut seen_request_paths: BTreeSet<String> = BTreeSet::new();

    for (run_name, run_dir) in run_dirs {
        let approvals_dir = run_dir.join("approvals");
        let mut requests_in_run = Vec::new();
        if let Ok(meta) = fs::symlink_metadata(&approvals_dir) {
            if is_link_or_reparse_point(&meta) {
                posture_notes.push(format!(
                    "`.base/runs/{run_name}/approvals` traverses a symlink or reparse point"
                ));
            } else if meta.is_dir() {
                let mut app_files = Vec::new();
                collect_files_no_links(
                    &approvals_dir,
                    project_root,
                    &mut app_files,
                    posture_notes,
                )?;
                for path in app_files {
                    let rel = path
                        .strip_prefix(project_root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let Some(bytes) = read_safe_relative_file(project_root, &rel)? else {
                        posture_notes.push(format!("`{rel}` traverses a symlink or reparse point"));
                        continue;
                    };
                    let sha = digest(&bytes);
                    manifest.insert(rel.clone(), sha.clone());
                    if rel.ends_with(".request") {
                        request_digests.insert(rel.clone(), sha);
                        if seen_request_paths.insert(rel.clone()) {
                            requests_in_run.push(rel);
                        }
                    } else if rel.ends_with(".md") && seen_approval_paths.insert(rel.clone()) {
                        resolved_paths.insert(rel.clone());
                        let text = String::from_utf8_lossy(&bytes);
                        approvals.push(parse_approval_record(
                            run_name,
                            &rel,
                            &sha,
                            &text,
                            posture_notes,
                        ));
                    }
                }
            }
        }
        // Inspect configured StageApproval paths directly (supports custom `satisfied-by` locations).
        for gate in gates.iter().filter(|g| g.kind == GateKind::StageApproval) {
            let approval_rel = format!(".base/runs/{run_name}/{}", gate.approval_path());
            let request_rel = format!(".base/runs/{run_name}/{}", gate.request_path());

            let req_disk = project_root.join(&request_rel);
            if fs::symlink_metadata(&req_disk).is_ok() {
                if let Some(bytes) = read_safe_relative_file(project_root, &request_rel)? {
                    let sha = digest(&bytes);
                    manifest.insert(request_rel.clone(), sha.clone());
                    request_digests.insert(request_rel.clone(), sha);
                    if seen_request_paths.insert(request_rel.clone()) {
                        requests_in_run.push(request_rel);
                    }
                } else {
                    posture_notes.push(format!(
                        "`{request_rel}` traverses a symlink or reparse point"
                    ));
                }
            }

            let app_disk = project_root.join(&approval_rel);
            if fs::symlink_metadata(&app_disk).is_ok() {
                if let Some(bytes) = read_safe_relative_file(project_root, &approval_rel)? {
                    let sha = digest(&bytes);
                    manifest.insert(approval_rel.clone(), sha.clone());
                    if seen_approval_paths.insert(approval_rel.clone()) {
                        resolved_paths.insert(approval_rel.clone());
                        let text = String::from_utf8_lossy(&bytes);
                        approvals.push(parse_approval_record(
                            run_name,
                            &approval_rel,
                            &sha,
                            &text,
                            posture_notes,
                        ));
                    }
                } else {
                    posture_notes.push(format!(
                        "`{approval_rel}` traverses a symlink or reparse point"
                    ));
                }
            }
        }

        for req_rel in requests_in_run {
            let expected_md = req_rel.strip_suffix(".request").unwrap_or(&req_rel);
            if !resolved_paths.contains(expected_md) {
                pending_requests.push(req_rel);
            }
        }

        let evidence_dir = run_dir.join("evidence");
        if let Ok(meta) = fs::symlink_metadata(&evidence_dir) {
            if is_link_or_reparse_point(&meta) {
                posture_notes.push(format!(
                    "`.base/runs/{run_name}/evidence` traverses a symlink or reparse point"
                ));
            } else if meta.is_dir() {
                let mut ev_files = Vec::new();
                collect_files_no_links(&evidence_dir, project_root, &mut ev_files, posture_notes)?;
                for path in ev_files {
                    let rel = path
                        .strip_prefix(project_root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Some(bytes) = read_safe_relative_file(project_root, &rel)? else {
                        posture_notes.push(format!("`{rel}` traverses a symlink or reparse point"));
                        continue;
                    };
                    if rel.ends_with(".dsse.json") {
                        manifest.insert(rel, digest(&bytes));
                        continue;
                    }
                    let is_verify_file = rel.contains("/evidence/verifications/");
                    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                        if is_verify_file {
                            posture_notes.push(format!("malformed verifier JSON `{rel}`"));
                        }
                        continue;
                    };
                    if let (Some(suite), Some(verdict), Some(checks)) = (
                        value.get("suite").and_then(Value::as_str),
                        value.get("verdict").and_then(Value::as_str),
                        value.get("checks").and_then(Value::as_array),
                    ) {
                        let sha = digest(&bytes);
                        manifest.insert(rel.clone(), sha.clone());
                        let checks_passed = checks
                            .iter()
                            .filter(|c| c.get("verdict").and_then(Value::as_str) == Some("pass"))
                            .count();
                        let reported_verdict = if verdict.eq_ignore_ascii_case("pass")
                            && (checks.is_empty() || checks_passed != checks.len())
                        {
                            posture_notes.push(format!(
                                "verifier evidence `{rel}` reports pass despite {checks_passed}/{} passing checks",
                                checks.len()
                            ));
                            "inconclusive".to_owned()
                        } else {
                            verdict.to_owned()
                        };
                        let finished_at = value
                            .get("finished_at")
                            .and_then(Value::as_str)
                            .unwrap_or("-")
                            .to_owned();
                        if let Err(ts_err) = super::verify::parse_verifier_finished_at(&finished_at)
                        {
                            posture_notes.push(format!(
                                "verifier evidence `{rel}` timestamp failed verification: {ts_err}"
                            ));
                        }
                        let signature_status = match super::verify::verify_evidence_signature_value(
                            &value,
                            &rel,
                            signing_key,
                            trusted_keys,
                            require_signed,
                        ) {
                            Ok(status) => status.to_owned(),
                            Err(sig_err) => {
                                posture_notes.push(format!(
                                    "verifier evidence `{rel}` signature issue: {sig_err}"
                                ));
                                if sig_err.contains("without `--key-file`")
                                    || sig_err.contains("without `--public-key`")
                                {
                                    "unverified-no-key".to_owned()
                                } else if sig_err.contains("unsigned") {
                                    "unsigned".to_owned()
                                } else {
                                    "invalid".to_owned()
                                }
                            }
                        };
                        let sequence = value.get("sequence").and_then(Value::as_u64);
                        let git_head = value
                            .get("git_head")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        if let Some(ref ev_head) = git_head
                            && project_root.join(".git").exists()
                            && !super::verify::git_repo_is_shallow(project_root)
                            && !super::verify::git_head_reachable(project_root, ev_head)
                        {
                            posture_notes.push(format!(
                                "verifier evidence `{rel}` references unreachable git_head `{ev_head}` (possible cross-repository replay)"
                            ));
                        }
                        verifiers.push(VerifierAuditRecord {
                            run: run_name.clone(),
                            suite: suite.to_owned(),
                            verdict: reported_verdict,
                            started_at: value
                                .get("started_at")
                                .and_then(Value::as_str)
                                .unwrap_or("-")
                                .to_owned(),
                            finished_at,
                            checks_total: checks.len(),
                            checks_passed,
                            sequence,
                            git_head,
                            signature_status,
                            path: rel,
                            sha256: sha,
                        });
                    } else if is_verify_file {
                        posture_notes
                            .push(format!("incomplete verifier evidence schema in `{rel}`"));
                    }
                }
            }
        }
    }

    approvals.sort_by(|a, b| a.path.cmp(&b.path));
    pending_requests.sort();
    verifiers.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(RunArtifactsCollection {
        approvals,
        pending_requests,
        verifiers,
        request_digests,
    })
}

#[derive(Clone, Copy)]
struct ApprovalVerifyOpts<'a> {
    signing_key: Option<&'a [u8]>,
    trusted_keys: &'a [crate::attest::TrustedKey],
    require_signed: bool,
}

fn verify_approvals(
    project_root: &Path,
    gates: &[Gate],
    approvals: &mut [ApprovalAuditRecord],
    verifiers: &[VerifierAuditRecord],
    request_digests: &BTreeMap<String, String>,
    opts: ApprovalVerifyOpts<'_>,
    posture_notes: &mut Vec<String>,
) {
    let ApprovalVerifyOpts {
        signing_key,
        trusted_keys,
        require_signed,
    } = opts;
    let gate_map: BTreeMap<&str, &Gate> = gates.iter().map(|g| (g.id.as_str(), g)).collect();
    let verifier_by_key: BTreeMap<(&str, &str), &VerifierAuditRecord> = verifiers
        .iter()
        .map(|v| ((v.run.as_str(), v.path.as_str()), v))
        .collect();
    let is_shallow_git = std::process::Command::new("git")
        .arg("-C")
        .arg(project_root)
        .args(["rev-parse", "--is-shallow-repository"])
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true");

    for approval in approvals.iter_mut() {
        let mut binding_issues = 0usize;
        let path_gate = gates
            .iter()
            .filter(|g| g.kind == GateKind::StageApproval)
            .find(|g| {
                format!(".base/runs/{}/{}", approval.run, g.approval_path())
                    .eq_ignore_ascii_case(&approval.path)
            });
        if let Some(expected_gate) = path_gate
            && approval.gate != expected_gate.id
        {
            binding_issues += 1;
            posture_notes.push(format!(
                "approval `{}` occupies path for gate `{}`, but declares gate `{}`",
                approval.path, expected_gate.id, approval.gate
            ));
        }
        let target_gate = path_gate.or_else(|| gate_map.get(approval.gate.as_str()).copied());
        let expected_req_path = target_gate
            .map(|g| format!(".base/runs/{}/{}", approval.run, g.request_path()))
            .unwrap_or_else(|| format!("{}.request", approval.path));

        if let Some(rec_req) = &approval.request_sha256 {
            if !is_sha256(rec_req) {
                binding_issues += 1;
                posture_notes.push(format!(
                    "approval `{}` has invalid request-sha256 `{rec_req}`",
                    approval.path
                ));
            } else {
                match request_digests.get(&expected_req_path) {
                    Some(actual) if constant_time_eq(rec_req.as_bytes(), actual.as_bytes()) => {}
                    Some(_) => {
                        binding_issues += 1;
                        posture_notes.push(format!(
                            "approval `{}` request-sha256 does not match `{expected_req_path}`",
                            approval.path
                        ));
                    }
                    None => {
                        binding_issues += 1;
                        posture_notes.push(format!(
                            "approval `{}` references missing or unsafe request `{expected_req_path}`",
                            approval.path
                        ));
                    }
                }
            }
        }

        if let Some(rec_ev_sha) = &approval.evidence_sha256
            && !is_sha256(rec_ev_sha)
        {
            binding_issues += 1;
            posture_notes.push(format!(
                "approval `{}` has invalid evidence-sha256 `{rec_ev_sha}`",
                approval.path
            ));
        }

        if let Some(ev_path) = &approval.evidence_path {
            if validate_relative_path(ev_path, "evidence path").is_err() {
                binding_issues += 1;
                posture_notes.push(format!(
                    "approval `{}` has unsafe evidence-path `{ev_path}`",
                    approval.path
                ));
            } else if let Some(verifier) =
                verifier_by_key.get(&(approval.run.as_str(), ev_path.as_str()))
            {
                if !verifier.verdict.eq_ignore_ascii_case("pass") {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "approval `{}` cites verifier evidence `{ev_path}` with non-passing verdict `{}`",
                        approval.path, verifier.verdict
                    ));
                }
                if require_signed && verifier.signature_status != "verified" {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "approval `{}` cites verifier evidence `{ev_path}` with signature posture `{}` (--require-signed is active)",
                        approval.path, verifier.signature_status
                    ));
                }
                if let Some(rec_sha) = &approval.evidence_sha256
                    && !constant_time_eq(rec_sha.as_bytes(), verifier.sha256.as_bytes())
                {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "approval `{}` evidence-sha256 mismatch against `{ev_path}`",
                        approval.path
                    ));
                } else if approval.evidence_sha256.is_none() {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "approval `{}` cites evidence-path `{ev_path}` without evidence-sha256",
                        approval.path
                    ));
                }
                if let Some(req_suite) = &approval.required_verifier
                    && &verifier.suite != req_suite
                {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "approval `{}` requires verifier `{req_suite}` but evidence `{ev_path}` is for `{}`",
                        approval.path, verifier.suite
                    ));
                }
                if let Some(ev_head) = &verifier.git_head
                    && !is_shallow_git
                    && project_root.join(".git").exists()
                    && !super::verify::git_head_reachable(project_root, ev_head)
                {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "approval `{}` verifier evidence `{ev_path}` references unreachable git_head `{ev_head}` (possible cross-repository replay)",
                        approval.path
                    ));
                }
            } else {
                binding_issues += 1;
                posture_notes.push(format!(
                    "approval `{}` references missing verifier evidence `{ev_path}`",
                    approval.path
                ));
            }
        } else if approval.evidence_sha256.is_some() {
            binding_issues += 1;
            posture_notes.push(format!(
                "approval `{}` records evidence-sha256 without evidence-path",
                approval.path
            ));
        }

        if approval.verdict.eq_ignore_ascii_case("approved")
            && let Some(gate) = target_gate
            && let Some(cfg_suite) = &gate.require_verifier
        {
            if approval.required_verifier.as_deref() != Some(cfg_suite.as_str())
                || approval.evidence_path.is_none()
                || approval.evidence_sha256.is_none()
            {
                binding_issues += 1;
                posture_notes.push(format!(
                    "gate `{}` requires verifier `{cfg_suite}`, but approval `{}` lacks bound evidence",
                    gate.id, approval.path
                ));
            }
            let matching_reports: Vec<&VerifierAuditRecord> = verifiers
                .iter()
                .filter(|v| v.run == approval.run && &v.suite == cfg_suite)
                .collect();
            for report in &matching_reports {
                if super::verify::parse_verifier_finished_at(&report.finished_at).is_err() {
                    binding_issues += 1;
                }
            }
            let latest_for_suite = matching_reports.into_iter().max_by(|a, b| {
                let a_ts =
                    super::verify::parse_verifier_finished_at(&a.finished_at).unwrap_or(i64::MAX);
                let b_ts =
                    super::verify::parse_verifier_finished_at(&b.finished_at).unwrap_or(i64::MAX);
                a.sequence
                    .unwrap_or(0)
                    .cmp(&b.sequence.unwrap_or(0))
                    .then_with(|| a_ts.cmp(&b_ts))
                    .then_with(|| a.finished_at.cmp(&b.finished_at))
                    .then_with(|| a.path.cmp(&b.path))
            });
            match latest_for_suite {
                Some(latest) if latest.verdict.eq_ignore_ascii_case("pass") => {
                    if require_signed && latest.signature_status != "verified" {
                        binding_issues += 1;
                        posture_notes.push(format!(
                            "gate `{}` requires signed verifier `{cfg_suite}` evidence, but `{}` is `{}` (--require-signed is active)",
                            gate.id, latest.path, latest.signature_status
                        ));
                    }
                }
                Some(latest) => {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "gate `{}` requires passing verifier `{cfg_suite}`, but latest report `{}` has verdict `{}`",
                        gate.id, latest.path, latest.verdict
                    ));
                }
                None => {
                    binding_issues += 1;
                    posture_notes.push(format!(
                        "gate `{}` requires passing verifier `{cfg_suite}`, but no verifier report exists in run `{}`",
                        gate.id, approval.run
                    ));
                }
            }
        }

        if let Some(head) = &approval.git_head
            && !is_shallow_git
            && project_root.join(".git").exists()
            && !super::verify::git_head_reachable(project_root, head)
        {
            binding_issues += 1;
            posture_notes.push(format!(
                "approval `{}` references unreachable git-head `{head}` (possible cross-repository replay)",
                approval.path
            ));
        }

        if approval.non_canonical_lines {
            binding_issues += 1;
            posture_notes.push(format!(
                "approval `{}` contains non-canonical lines",
                approval.path
            ));
        }
        if approval.empty_note {
            binding_issues += 1;
            posture_notes.push(format!(
                "approval `{}` has an empty `- note:` field",
                approval.path
            ));
        }

        approval.binding_status = if binding_issues > 0 {
            "mismatch".to_owned()
        } else if approval.request_sha256.is_some() {
            "verified".to_owned()
        } else {
            "unbound".to_owned()
        };

        let has_sig_metadata = approval.signature.is_some()
            || approval.signature_alg.is_some()
            || approval.signer_key_id.is_some();
        if has_sig_metadata {
            let alg = approval.signature_alg.as_deref();
            let base_valid = approval.request_sha256.as_deref().is_some_and(is_sha256)
                && !approval.verdict.eq_ignore_ascii_case("malformed")
                && !approval.non_canonical_lines
                && !approval.empty_note;
            let req_sha = approval.request_sha256.as_deref().unwrap_or("");
            let payload = canonical_approval_signing_payload(&ApprovalSigningFields {
                run: &approval.run,
                gate: &approval.gate,
                verdict: &approval.verdict,
                by: &approval.by,
                at: &approval.at,
                note: approval.note.as_deref(),
                request_sha256: req_sha,
                required_verifier: approval.required_verifier.as_deref(),
                evidence_path: approval.evidence_path.as_deref(),
                evidence_sha256: approval.evidence_sha256.as_deref(),
                git_head: approval.git_head.as_deref(),
            });
            match alg {
                Some("ed25519-dsse")
                    if base_valid
                        && approval
                            .signature
                            .as_deref()
                            .is_some_and(|s| !s.trim().is_empty()) =>
                {
                    if trusted_keys.is_empty() {
                        approval.signature_status = "unverified-no-key".to_owned();
                        posture_notes.push(format!(
                            "Ed25519-signed approval `{}` could not be verified without `--public-key` or `[trust].trusted-keys`",
                            approval.path
                        ));
                    } else {
                        let sig = approval.signature.as_deref().expect("checked");
                        match crate::attest::verify_ed25519_bytes(
                            &payload,
                            sig,
                            approval.signer_key_id.as_deref(),
                            trusted_keys,
                        ) {
                            Ok(_) => approval.signature_status = "verified".to_owned(),
                            Err(err) => {
                                approval.signature_status = "invalid".to_owned();
                                posture_notes.push(format!(
                                    "Ed25519 signature verification failed for `{}`: {err}",
                                    approval.path
                                ));
                            }
                        }
                    }
                }
                Some("hmac-sha256")
                    if base_valid && approval.signature.as_deref().is_some_and(is_sha256) =>
                {
                    if let Some(key) = signing_key {
                        let sig = approval.signature.as_deref().expect("checked");
                        let expected = hmac_sha256_hex(key, &payload);
                        if constant_time_eq(sig.as_bytes(), expected.as_bytes()) {
                            approval.signature_status = "verified".to_owned();
                        } else {
                            approval.signature_status = "invalid".to_owned();
                            posture_notes.push(format!(
                                "HMAC-SHA256 signature verification failed for `{}`",
                                approval.path
                            ));
                        }
                    } else {
                        approval.signature_status = "unverified-no-key".to_owned();
                        posture_notes.push(format!(
                            "signed approval `{}` could not be verified without `--key-file` or `BASE_SIGNING_KEY`",
                            approval.path
                        ));
                    }
                }
                _ => {
                    approval.signature_status = "invalid".to_owned();
                    posture_notes.push(format!(
                        "approval `{}` has invalid or non-canonical signed metadata",
                        approval.path
                    ));
                }
            }
        } else {
            approval.signature_status = "unsigned".to_owned();
            if require_signed {
                posture_notes.push(format!(
                    "approval `{}` is unsigned (--require-signed is active)",
                    approval.path
                ));
            }
        }
    }
}

fn parse_approval_record(
    run: &str,
    path: &str,
    sha256: &str,
    text: &str,
    posture_notes: &mut Vec<String>,
) -> ApprovalAuditRecord {
    let mut gate = String::new();
    let mut run_field: Option<String> = None;
    let mut verdict: Option<String> = None;
    let mut verdict_count = 0usize;
    let mut by = String::from("unknown");
    let mut at = String::from("-");
    let mut note = None;
    let mut request_sha256 = None;
    let mut required_verifier = None;
    let mut evidence_path = None;
    let mut evidence_sha256 = None;
    let mut git_head = None;
    let mut signature_alg = None;
    let mut signer_key_id = None;
    let mut signature = None;
    let mut seen_keys: BTreeSet<&'static str> = BTreeSet::new();
    let mut duplicate_keys = false;
    let mut non_canonical_lines = false;
    let mut empty_note = false;
    let mut saw_header = false;

    for line in text.lines() {
        let trimmed = line.trim();
        let assign_unique =
            |key: &'static str, seen: &mut BTreeSet<&'static str>, dup: &mut bool| {
                if !seen.insert(key) {
                    *dup = true;
                }
            };
        if let Some(rest) = trimmed.strip_prefix("- gate:") {
            assign_unique("gate", &mut seen_keys, &mut duplicate_keys);
            gate = rest.trim().to_owned();
        } else if let Some(rest) = trimmed.strip_prefix("- run:") {
            assign_unique("run", &mut seen_keys, &mut duplicate_keys);
            run_field = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- verdict:") {
            verdict_count += 1;
            verdict = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- by:") {
            assign_unique("by", &mut seen_keys, &mut duplicate_keys);
            by = rest.trim().to_owned();
        } else if let Some(rest) = trimmed.strip_prefix("- at:") {
            assign_unique("at", &mut seen_keys, &mut duplicate_keys);
            at = rest.trim().to_owned();
        } else if let Some(rest) = trimmed.strip_prefix("- note:") {
            assign_unique("note", &mut seen_keys, &mut duplicate_keys);
            let val = rest.trim();
            if val.is_empty() {
                empty_note = true;
            }
            note = Some(val.to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- request-sha256:") {
            assign_unique("request-sha256", &mut seen_keys, &mut duplicate_keys);
            request_sha256 = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- required-verifier:") {
            assign_unique("required-verifier", &mut seen_keys, &mut duplicate_keys);
            required_verifier = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- evidence-path:") {
            assign_unique("evidence-path", &mut seen_keys, &mut duplicate_keys);
            evidence_path = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- evidence-sha256:") {
            assign_unique("evidence-sha256", &mut seen_keys, &mut duplicate_keys);
            evidence_sha256 = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- git-head:") {
            assign_unique("git-head", &mut seen_keys, &mut duplicate_keys);
            git_head = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- signature-alg:") {
            assign_unique("signature-alg", &mut seen_keys, &mut duplicate_keys);
            signature_alg = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- signer-key-id:") {
            assign_unique("signer-key-id", &mut seen_keys, &mut duplicate_keys);
            signer_key_id = Some(rest.trim().to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("- signature:") {
            assign_unique("signature", &mut seen_keys, &mut duplicate_keys);
            signature = Some(rest.trim().to_owned());
        } else if trimmed.is_empty() {
        } else if !saw_header && trimmed.starts_with("# Gate decision:") {
            saw_header = true;
        } else {
            non_canonical_lines = true;
        }
    }
    if gate.is_empty() {
        gate = Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gate")
            .to_owned();
    }
    if duplicate_keys {
        posture_notes.push(format!(
            "approval artifact `{path}` contains duplicate metadata keys"
        ));
    }
    if let Some(rf) = &run_field
        && rf != run
    {
        posture_notes.push(format!(
            "approval artifact `{path}` declares run `{rf}`, expected `{run}`"
        ));
    }
    let verdict = if verdict_count != 1 || duplicate_keys {
        "malformed".to_owned()
    } else {
        verdict
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "malformed".to_owned())
    };
    ApprovalAuditRecord {
        run: run.to_owned(),
        gate,
        verdict,
        by,
        at,
        note,
        request_sha256,
        required_verifier,
        evidence_path,
        evidence_sha256,
        git_head,
        signature_alg,
        signer_key_id,
        signature,
        binding_status: "unbound".to_owned(),
        signature_status: "unsigned".to_owned(),
        path: path.to_owned(),
        sha256: sha256.to_owned(),
        non_canonical_lines,
        empty_note,
    }
}

fn render_audit_markdown(p: &AuditPacket) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Compliance Audit Packet: {}", p.repository);
    let _ = writeln!(out);
    let _ = writeln!(out, "- generated_at: {}", p.generated_at);
    let _ = writeln!(out, "- base_version: {}", p.base_version);
    let _ = writeln!(out, "- scope: {}", p.scope);
    let _ = writeln!(out, "- posture: **{}**", p.posture);
    let _ = writeln!(out, "- root_digest: `{}`", p.root_digest);
    let _ = writeln!(out, "- default_branch: `{}`", p.default_branch);
    let _ = writeln!(out, "- targets: {}", p.targets.join(", "));
    let _ = writeln!(out);

    let _ = writeln!(out, "## Posture Assessment");
    for note in &p.posture_notes {
        let _ = writeln!(out, "- {note}");
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Declared Governance Gates ({})", p.gates.len());
    for g in &p.gates {
        let req_suffix = g
            .require_verifier
            .as_deref()
            .map(|suite| format!(" (requires verifier `{suite}`)"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "- `{}` [{}]{req_suffix} — {}",
            g.id, g.kind, g.description
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Pack & Generated Surface Integrity");
    for pack in &p.packs {
        let _ = writeln!(
            out,
            "- pack `{}` v{} ({} files): **{}**",
            pack.id, pack.version, pack.file_count, pack.status
        );
    }
    let _ = writeln!(
        out,
        "- generated surfaces: {}/{} clean ({} drifted, {} missing)",
        p.generated_surfaces.clean,
        p.generated_surfaces.total,
        p.generated_surfaces.drifted,
        p.generated_surfaces.missing
    );
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "## Stage Approvals & Gates ({} · {} verified sigs, {} unsigned, {} unverified, {} invalid)",
        p.approvals.len(),
        p.signature_summary.verified,
        p.signature_summary.unsigned,
        p.signature_summary.unverified_no_key,
        p.signature_summary.invalid
    );
    for a in &p.approvals {
        let note_suffix = a
            .note
            .as_deref()
            .map(|n| format!(" — {n}"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "- `{}` on run `{}`: **{}** by `{}` at `{}` [binding: `{}`, sig: `{}`]{note_suffix} (`{}`)",
            a.gate, a.run, a.verdict, a.by, a.at, a.binding_status, a.signature_status, a.sha256
        );
    }
    if !p.pending_approvals.is_empty() {
        let _ = writeln!(
            out,
            "- pending requests: {}",
            p.pending_approvals.join(", ")
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "## Work-Item Verdicts ({} total: {} pass, {} fail, {} open)",
        p.work_summary.total,
        p.work_summary.done_pass,
        p.work_summary.done_fail,
        p.work_summary.todo + p.work_summary.doing + p.work_summary.review
    );
    for w in &p.work_summary.items {
        let _ = writeln!(
            out,
            "- `{}` [{} · {}] — {} (`{}`)",
            w.id, w.status, w.verdict, w.title, w.sha256
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Verifier Evidence ({})", p.verifiers.len());
    for v in &p.verifiers {
        let _ = writeln!(
            out,
            "- `{}` on `{}`: **{}** ({}/{} checks passed) [`{}`]",
            v.suite, v.run, v.verdict, v.checks_passed, v.checks_total, v.sha256
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(
        out,
        "## Tamper-Evident Evidence Manifest ({} files)",
        p.manifest.len()
    );
    for entry in &p.manifest {
        let _ = writeln!(out, "- `{}` · `{}`", entry.sha256, entry.path);
    }
    out
}

fn render_audit_html(p: &AuditPacket) -> String {
    let posture_color = if p.posture == "verified" {
        "#16a34a"
    } else {
        "#dc2626"
    };
    let posture_label = if p.posture == "verified" {
        "VERIFIED"
    } else {
        "ATTENTION REQUIRED"
    };

    let notes_html = p
        .posture_notes
        .iter()
        .map(|n| format!("<li>{}</li>", escape_html(n)))
        .collect::<Vec<_>>()
        .join("\n");

    let gates_html = if p.gates.is_empty() {
        "<tr><td colspan=\"4\" class=\"muted\">No gates declared.</td></tr>".to_owned()
    } else {
        p.gates
            .iter()
            .map(|g| {
                let req = g.require_verifier.as_deref().unwrap_or("—");
                format!(
                    "<tr><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td><td>{}</td></tr>",
                    escape_html(&g.id),
                    escape_html(&g.kind),
                    escape_html(req),
                    escape_html(&g.description),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let pack_rows = if p.packs.is_empty() {
        "<tr><td colspan=\"4\" class=\"muted\">No vendored packs declared.</td></tr>".to_owned()
    } else {
        p.packs
            .iter()
            .map(|pack| {
                let cls = if pack.status == "verified" {
                    "sev-ok"
                } else {
                    "sev-high"
                };
                format!(
                    "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td><span class=\"badge {cls}\">{}</span></td></tr>",
                    escape_html(&pack.id),
                    escape_html(&pack.version),
                    pack.file_count,
                    escape_html(&pack.status),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let approval_rows = if p.approvals.is_empty() {
        "<tr><td colspan=\"8\" class=\"muted\">No recorded stage-approval artifacts in scope.</td></tr>".to_owned()
    } else {
        p.approvals
            .iter()
            .map(|a| {
                let cls = if a.verdict.eq_ignore_ascii_case("approved") {
                    "sev-ok"
                } else {
                    "sev-high"
                };
                let bind_cls = match a.binding_status.as_str() {
                    "verified" => "sev-ok",
                    "unbound" => "sev-med",
                    _ => "sev-high",
                };
                let sig_cls = match a.signature_status.as_str() {
                    "verified" => "sev-ok",
                    "unsigned" => "sev-med",
                    _ => "sev-high",
                };
                let note = a.note.as_deref().unwrap_or("—");
                format!(
                    "<tr><td><code>{}</code></td><td><code>{}</code></td><td><span class=\"badge {cls}\">{}</span></td><td><span class=\"badge {bind_cls}\">{}</span></td><td><span class=\"badge {sig_cls}\">{}</span></td><td>{}</td><td><code>{}</code></td><td>{}</td></tr>",
                    escape_html(&a.run),
                    escape_html(&a.gate),
                    escape_html(&a.verdict),
                    escape_html(&a.binding_status),
                    escape_html(&a.signature_status),
                    escape_html(&a.by),
                    escape_html(&a.at),
                    escape_html(note),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let approval_subtitle = format!(
        "{} pending · {} verified sigs · {} unsigned",
        p.pending_approvals.len(),
        p.signature_summary.verified,
        p.signature_summary.unsigned,
    );

    let verifier_rows = if p.verifiers.is_empty() {
        "<tr><td colspan=\"5\" class=\"muted\">No retained verifier evidence files in scope.</td></tr>".to_owned()
    } else {
        p.verifiers
            .iter()
            .map(|v| {
                let cls = if v.verdict.eq_ignore_ascii_case("pass") {
                    "sev-ok"
                } else if v.verdict.eq_ignore_ascii_case("inconclusive") {
                    "sev-med"
                } else {
                    "sev-high"
                };
                format!(
                    "<tr><td><code>{}</code></td><td><code>{}</code></td><td><span class=\"badge {cls}\">{}</span></td><td>{}/{}</td><td><code>{}</code></td></tr>",
                    escape_html(&v.run),
                    escape_html(&v.suite),
                    escape_html(&v.verdict),
                    v.checks_passed,
                    v.checks_total,
                    escape_html(&v.sha256[..16.min(v.sha256.len())]),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let work_rows = if p.work_summary.items.is_empty() {
        "<tr><td colspan=\"5\" class=\"muted\">No work items recorded.</td></tr>".to_owned()
    } else {
        p.work_summary
            .items
            .iter()
            .map(|w| {
                let cls = match w.verdict.as_str() {
                    "pass" => "sev-ok",
                    "fail" => "sev-high",
                    _ => "sev-med",
                };
                format!(
                    "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td><span class=\"badge {cls}\">{}</span></td><td><code>{}</code></td></tr>",
                    escape_html(&w.id),
                    escape_html(&w.title),
                    escape_html(&w.status),
                    escape_html(&w.verdict),
                    escape_html(&w.sha256[..16.min(w.sha256.len())]),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let manifest_rows = p
        .manifest
        .iter()
        .map(|m| {
            format!(
                "<tr><td class=\"hash-cell\"><code>{}</code></td><td class=\"hash-cell\"><code>{}</code></td></tr>",
                escape_html(&m.sha256),
                escape_html(&m.path)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let pack_verified = p.packs.iter().filter(|pk| pk.status == "verified").count();
    let pack_subtitle = if p.packs.is_empty() {
        "no vendored packs".to_owned()
    } else if pack_verified == p.packs.len() {
        "SHA-256 verified".to_owned()
    } else {
        format!("{pack_verified}/{} SHA-256 verified", p.packs.len())
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Base Compliance Audit Packet — {repo}</title>
  <style>
    :root {{
      --bg: #0b0f17; --card: #121826; --border: #222b3d; --fg: #e6edf7; --muted: #94a3b8;
      --accent: #38bdf8; --ok: #16a34a; --med: #d97706; --high: #dc2626;
    }}
    @media (prefers-color-scheme: light) {{
      :root {{
        --bg: #f8fafc; --card: #ffffff; --border: #e2e8f0; --fg: #0f172a; --muted: #475569;
        --accent: #0284c7;
      }}
    }}
    @media print {{
      body {{ background: #fff; color: #0f172a; padding: 12px; }}
      .card {{ border-color: #cbd5e1; break-inside: avoid; }}
      .no-print {{ display: none !important; }}
    }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; padding: 32px 20px; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.5; }}
    .wrap {{ max-width: 1080px; margin: 0 auto; display: grid; gap: 20px; }}
    .card {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 20px 24px; min-width: 0; }}
    .hero {{ display: flex; justify-content: space-between; align-items: center; gap: 20px; flex-wrap: wrap; }}
    .posture {{ padding: 14px 18px; border-radius: 12px; background: {posture_color}; color: #fff; font-weight: 700; text-align: center; min-width: 170px; }}
    .eyebrow {{ font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--accent); font-weight: 600; }}
    h1 {{ margin: 4px 0 8px; font-size: 22px; }}
    h2 {{ margin: 0 0 12px; font-size: 16px; }}
    .muted {{ color: var(--muted); font-size: 13px; }}
    .digest-box {{ display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-top: 10px; padding: 10px 12px; border: 1px solid var(--border); border-radius: 8px; background: rgba(56, 189, 248, 0.06); }}
    #root-digest, .hash-cell {{ word-break: break-all; overflow-wrap: anywhere; }}
    .btn {{ background: transparent; border: 1px solid var(--border); color: var(--fg); padding: 4px 10px; border-radius: 6px; font-size: 12px; font-weight: 600; cursor: pointer; }}
    .kpi-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 14px; }}
    .kpi-val {{ font-size: 24px; font-weight: 700; margin: 4px 0; }}
    .badge {{ font-size: 11px; text-transform: uppercase; font-weight: 700; padding: 2px 8px; border-radius: 6px; color: #fff; display: inline-block; }}
    .sev-ok {{ background: var(--ok); }}
    .sev-med {{ background: var(--med); }}
    .sev-high {{ background: var(--high); }}
    .table-wrap {{ width: 100%; overflow-x: auto; }}
    table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
    th, td {{ text-align: left; padding: 8px 10px; border-bottom: 1px solid var(--border); }}
    th {{ color: var(--muted); font-weight: 600; font-size: 11px; text-transform: uppercase; }}
    code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }}
    ul {{ margin: 0; padding-left: 18px; display: grid; gap: 6px; font-size: 14px; }}
  </style>
</head>
<body>
  <main class="wrap">
    <section class="card hero">
      <div>
        <div class="eyebrow">Base Compliance Audit Packet · v{version} · {generated_at}</div>
        <h1>{repo}</h1>
        <div class="muted">Scope: {scope} · Default branch: <code>{branch}</code> · Targets: {targets} · {history_entries} history records</div>
        <div class="digest-box">
          <span class="eyebrow">Root SHA-256</span>
          <code id="root-digest" data-digest="{root_digest}">{root_digest}</code>
          <button type="button" id="copy-digest" class="btn no-print">Copy Digest</button>
        </div>
      </div>
      <div class="posture">{posture_label}</div>
    </section>

    <section class="kpi-grid">
      <div class="card"><div class="eyebrow">Generated Surfaces</div><div class="kpi-val">{clean_surfaces}/{total_surfaces}</div><div class="muted">{drifted_surfaces} drifted · {missing_surfaces} missing</div></div>
      <div class="card"><div class="eyebrow">Vendored Packs</div><div class="kpi-val">{pack_count}</div><div class="muted">{pack_subtitle}</div></div>
      <div class="card"><div class="eyebrow">Stage Approvals</div><div class="kpi-val">{approval_count}</div><div class="muted">{approval_subtitle}</div></div>
      <div class="card"><div class="eyebrow">Work Items Pass</div><div class="kpi-val">{done_pass}/{work_total}</div><div class="muted">{done_fail} failed · {work_open} open</div></div>
    </section>

    <section class="card">
      <h2>Verification Posture &amp; Exceptions</h2>
      <ul>{notes_html}</ul>
    </section>

    <section class="card">
      <h2>Declared Governance Gates</h2>
      <div class="table-wrap"><table>
        <thead><tr><th>Gate</th><th>Kind</th><th>Require Verifier</th><th>Description</th></tr></thead>
        <tbody>{gates_html}</tbody>
      </table></div>
    </section>

    <section class="card">
      <h2>Vendored Pack Integrity</h2>
      <div class="table-wrap"><table>
        <thead><tr><th>Pack</th><th>Version</th><th>Files</th><th>Status</th></tr></thead>
        <tbody>{pack_rows}</tbody>
      </table></div>
    </section>

    <section class="card">
      <h2>Human Stage-Approval Gate Log</h2>
      <div class="table-wrap"><table>
        <thead><tr><th>Run</th><th>Gate</th><th>Verdict</th><th>Binding</th><th>Signature</th><th>Decided By</th><th>Timestamp (UTC)</th><th>Note</th></tr></thead>
        <tbody>{approval_rows}</tbody>
      </table></div>
    </section>

    <section class="card">
      <h2>Verifier Evidence Ledger</h2>
      <div class="table-wrap"><table>
        <thead><tr><th>Run</th><th>Suite</th><th>Verdict</th><th>Checks</th><th>SHA-256 Prefix</th></tr></thead>
        <tbody>{verifier_rows}</tbody>
      </table></div>
    </section>

    <section class="card">
      <h2>Work-Item &amp; Verdict Ledger</h2>
      <div class="table-wrap"><table>
        <thead><tr><th>ID</th><th>Title</th><th>Status</th><th>Verdict</th><th>SHA-256 Prefix</th></tr></thead>
        <tbody>{work_rows}</tbody>
      </table></div>
    </section>

    <section class="card">
      <h2>Tamper-Evident Evidence Manifest ({manifest_count} Files)</h2>
      <div class="table-wrap"><table>
        <thead><tr><th>SHA-256 Digest</th><th>Repository Relative Path</th></tr></thead>
        <tbody>{manifest_rows}</tbody>
      </table></div>
    </section>
  </main>
  <script>
    (function () {{
      var btn = document.getElementById('copy-digest');
      var el = document.getElementById('root-digest');
      function fallbackCopy(text) {{
        try {{
          var ta = document.createElement('textarea');
          ta.value = text;
          ta.setAttribute('readonly', '');
          ta.style.position = 'fixed';
          ta.style.opacity = '0';
          document.body.appendChild(ta);
          ta.select();
          var ok = document.execCommand('copy');
          document.body.removeChild(ta);
          return ok;
        }} catch (_) {{ return false; }}
      }}
      function showFeedback(label) {{
        btn.textContent = label;
        setTimeout(function () {{ btn.textContent = 'Copy Digest'; }}, 1800);
      }}
      if (btn && el) {{
        btn.addEventListener('click', function () {{
          var val = el.getAttribute('data-digest') || '';
          if (navigator.clipboard && window.isSecureContext) {{
            navigator.clipboard.writeText(val).then(function () {{
              showFeedback('Copied');
            }}).catch(function () {{
              showFeedback(fallbackCopy(val) ? 'Copied' : 'Select digest manually');
            }});
          }} else {{
            showFeedback(fallbackCopy(val) ? 'Copied' : 'Select digest manually');
          }}
        }});
      }}
    }})();
  </script>
</body>
</html>
"#,
        repo = escape_html(&p.repository),
        version = escape_html(&p.base_version),
        generated_at = escape_html(&p.generated_at),
        scope = escape_html(&p.scope),
        branch = escape_html(&p.default_branch),
        targets = escape_html(&p.targets.join(", ")),
        root_digest = escape_html(&p.root_digest),
        history_entries = p.history_entries,
        posture_color = posture_color,
        posture_label = posture_label,
        clean_surfaces = p.generated_surfaces.clean,
        total_surfaces = p.generated_surfaces.total,
        drifted_surfaces = p.generated_surfaces.drifted,
        missing_surfaces = p.generated_surfaces.missing,
        pack_count = p.packs.len(),
        pack_subtitle = escape_html(&pack_subtitle),
        approval_count = p.approvals.len(),
        approval_subtitle = escape_html(&approval_subtitle),
        done_pass = p.work_summary.done_pass,
        work_total = p.work_summary.total,
        done_fail = p.work_summary.done_fail,
        work_open = p.work_summary.todo + p.work_summary.doing + p.work_summary.review,
        notes_html = notes_html,
        gates_html = gates_html,
        pack_rows = pack_rows,
        approval_rows = approval_rows,
        verifier_rows = verifier_rows,
        work_rows = work_rows,
        manifest_count = p.manifest.len(),
        manifest_rows = manifest_rows,
    )
}

fn list(history: Vec<Value>, json: bool) -> Result<()> {
    if json {
        return print_json(&history);
    }
    if history.is_empty() {
        println!("no recorded runs");
        return Ok(());
    }
    println!(
        "{:<24} {:<12} {:<12} {:<10} OUTCOME",
        "SLUG", "DATE", "PIPELINE", "HARNESS"
    );
    for entry in history {
        println!(
            "{:<24} {:<12} {:<12} {:<10} {}",
            field(&entry, "slug"),
            field(&entry, "date"),
            field(&entry, "pipeline"),
            field(&entry, "harness"),
            field(&entry, "outcome")
        );
    }
    Ok(())
}

fn resolve_run_directory(project_root: &Path, slug: &str) -> Result<PathBuf> {
    validate_run_slug(slug)?;
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, ".base/runs")?
    {
        bail!("run directory root `{at}` traverses a symlink or reparse point");
    }
    let runs_root = project_root.join(".base/runs");
    let exact = runs_root.join(slug);
    if let Ok(meta) = fs::symlink_metadata(&exact) {
        if is_link_or_reparse_point(&meta) {
            bail!(
                "run directory {} is a symlink or reparse point",
                exact.display()
            );
        }
        if meta.is_dir() {
            return Ok(exact);
        }
    }
    let mut matches = fs::read_dir(&runs_root)
        .with_context(|| format!("cannot read {}", runs_root.display()))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let p = entry.path();
            fs::symlink_metadata(&p)
                .is_ok_and(|meta| !is_link_or_reparse_point(&meta) && meta.is_dir())
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(slug))
        })
        .map(|entry| entry.path());
    let first = matches
        .next()
        .with_context(|| format!("run `{slug}` not found"))?;
    if matches.next().is_some() {
        bail!("run slug `{slug}` is ambiguous; use the full directory name");
    }
    Ok(first)
}

fn show(project_root: &Path, slug: &str, history: Vec<Value>, json: bool) -> Result<()> {
    let directory = resolve_run_directory(project_root, slug)?;
    let directory_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .context("run directory has no valid name")?
        .to_owned();
    let mut raw_files = Vec::new();
    let mut ignored_links = Vec::new();
    collect_files_no_links(&directory, project_root, &mut raw_files, &mut ignored_links)?;
    let mut files: Vec<String> = raw_files
        .into_iter()
        .map(|path| {
            path.strip_prefix(project_root)
                .expect("run entry is below project")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    files.sort();
    let matching_history = history
        .into_iter()
        .filter(|entry| {
            entry
                .get("slug")
                .and_then(Value::as_str)
                .is_some_and(|value| value == slug || value == directory_name)
        })
        .collect();
    let report = RunReport {
        slug: directory_name,
        directory: directory
            .strip_prefix(project_root)
            .expect("run is below project")
            .to_string_lossy()
            .replace('\\', "/"),
        files,
        history: matching_history,
    };
    if json {
        print_json(&report)
    } else {
        println!("run: {}", report.slug);
        println!("directory: {}", report.directory);
        if report.files.is_empty() {
            println!("files: none");
        } else {
            println!("files:");
            for path in report.files {
                println!("  {path}");
            }
        }
        if !report.history.is_empty() {
            println!("history:");
            for entry in report.history {
                println!("  {}", serde_json::to_string(&entry)?);
            }
        }
        Ok(())
    }
}

fn load_history(project_root: &Path) -> Result<Vec<Value>> {
    let path = project_root.join(".base/history.jsonl");
    let Some(bytes) = read_safe_relative_file(project_root, ".base/history.jsonl")? else {
        return Ok(Vec::new());
    };
    let source = String::from_utf8(bytes)
        .with_context(|| format!("{} is not valid UTF-8", path.display()))?;
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            serde_json::from_str(line).with_context(|| {
                format!("invalid JSON on line {} of {}", index + 1, path.display())
            })
        })
        .collect()
}

fn field<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or("-")
}
