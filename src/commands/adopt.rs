use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use chrono::Utc;
use semver::Version;
use serde::Serialize;
use walkdir::WalkDir;

use crate::base_home;
use crate::canon::Canon;
use crate::cli::AdoptArgs;
use crate::config::{Config, PackRecord, validate_id, validate_pack_provenance};
use crate::lock::{LockMode, RepositoryLock};
use crate::pack;

use super::print_json;

#[derive(Debug, Serialize)]
struct AdoptReport {
    pack: String,
    version: String,
    action: &'static str,
    root: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    git_ref: Option<String>,
    files: Vec<String>,
    follow_ups: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PackUpdateEntry {
    pack: String,
    installed_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    available_version: Option<String>,
    status: &'static str,
    source: String,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    git_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    upgrade_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[derive(Debug, Serialize)]
struct PackUpdateReport {
    checked: usize,
    updates_available: usize,
    packs: Vec<PackUpdateEntry>,
}

pub fn run(project_root: &Path, args: AdoptArgs, json: bool) -> Result<()> {
    if let Some(from) = &args.from {
        validate_pack_provenance(from, "pack source")?;
    }
    if let Some(git_ref) = &args.git_ref {
        validate_pack_provenance(git_ref, "pack ref")?;
    }

    let mut config = Config::load(project_root)?;
    if args.check_updates {
        return check_updates(project_root, &config, &args, json);
    }

    let pack_id = args
        .pack
        .as_deref()
        .context("pack name is required unless --check-updates is used")?;
    validate_id(pack_id, "pack")?;

    let installed_index = config.packs.iter().position(|item| item.id == pack_id);
    if !args.upgrade && installed_index.is_some() {
        bail!(
            "pack `{pack_id}` is already adopted; use `base adopt {pack_id} --upgrade` for a newer version"
        );
    }
    if args.upgrade && installed_index.is_none() {
        bail!("pack `{pack_id}` is not adopted; omit --upgrade for the initial adoption");
    }

    let effective_source: Option<String> = if let Some(from) = &args.from {
        Some(canonicalize_local_source(from)?)
    } else if args.upgrade {
        installed_index.and_then(|idx| config.packs[idx].source.clone())
    } else {
        None
    };
    if args.git_ref.is_some() && effective_source.is_none() {
        bail!("--ref requires `--from <SOURCE>` or an adopted pack with a recorded `source`");
    }
    let effective_ref: Option<String> = if effective_source.is_some() {
        args.git_ref.clone().or_else(|| {
            if args.upgrade {
                installed_index.and_then(|idx| config.packs[idx].git_ref.clone())
            } else {
                None
            }
        })
    } else {
        None
    };

    let _global_lock;
    let mut temp_dirs = Vec::new();
    let mut git_cache: BTreeMap<(String, Option<String>), PathBuf> = BTreeMap::new();
    let source_root = if let Some(from) = &effective_source {
        resolve_external_pack_cached(
            from,
            effective_ref.as_deref(),
            pack_id,
            &mut temp_dirs,
            &mut git_cache,
        )?
    } else {
        let home = base_home()?;
        _global_lock = RepositoryLock::global(&home, LockMode::Shared)?;
        let packs_root = home.join("canon").join("packs");
        let source_root = pack::library_root(&home, pack_id);
        if !source_root.is_dir() {
            bail!(
                "no pack `{}` in {}; {}",
                pack_id,
                packs_root.display(),
                available_packs(&packs_root)
            );
        }
        source_root
    };

    if effective_source.is_some() {
        reject_pack_symlinks(&source_root, pack_id)?;
    }
    let manifest = pack::read_manifest(&source_root)?;
    pack::ensure_runtime_compatible(&manifest)?;
    let parsed_pack = Canon::load_pack_dir(&source_root, pack_id)
        .with_context(|| format!("pack `{pack_id}` failed canonical validation"))?;
    let observed_caps = pack::observe_capabilities(&parsed_pack);
    pack::validate_capabilities(&manifest, &observed_caps)?;

    let configured_signers = if !config.trust.allowed_pack_signers.is_empty() {
        &config.trust.allowed_pack_signers
    } else {
        &config.trust.trusted_keys
    };
    let trusted_pack_keys = crate::attest::load_project_trusted_keys(
        project_root,
        configured_signers,
        &args.public_keys,
    )?;
    let sig_status = pack::verify_pack_signature(&source_root, &trusted_pack_keys)?;
    let require_signed = args.require_signed || config.trust.require_signed_packs;
    if require_signed {
        match &sig_status {
            pack::PackSignatureStatus::Verified { .. } => {}
            pack::PackSignatureStatus::Unsigned => {
                bail!(
                    "refusing to adopt unsigned pack `{pack_id}` (missing `pack.dsse.json`; `[trust].require-signed-packs` or `--require-signed` is active)"
                );
            }
            pack::PackSignatureStatus::UnverifiedNoKey { key_id } => {
                bail!(
                    "refusing to adopt pack `{pack_id}` signed by `{key_id}` without a trusted public key in `[trust].allowed-pack-signers` or `--public-key`"
                );
            }
        }
    }

    let mut incoming = pack::build_record(&source_root)?;
    if incoming.id != pack_id {
        bail!(
            "pack folder `{}` contains manifest id `{}`",
            pack_id,
            incoming.id
        );
    }
    incoming.source = effective_source.clone();
    incoming.git_ref = effective_ref.clone();
    if let pack::PackSignatureStatus::Verified {
        key_id,
        envelope_sha256,
    } = sig_status
    {
        incoming.signer_key_id = Some(key_id);
        incoming.signature = Some(envelope_sha256);
    }

    let files = pack::collect_files(&source_root)?;
    let (action, follow_ups) = match (installed_index, args.upgrade) {
        (None, false) => {
            install_new(project_root, &mut config, &incoming, &files)?;
            (
                "adopted",
                vec![
                    "run `base check && base sync`".to_owned(),
                    "review pack policy and verifier commands before enabling generated hooks"
                        .to_owned(),
                    "put project-specific changes in .base/canon/ overrides, not .base/packs/"
                        .to_owned(),
                    "commit the pack, config, and regenerated surfaces together".to_owned(),
                ],
            )
        }
        (Some(index), true) => {
            let installed = config.packs[index].clone();
            pack::verify_installed(project_root, &installed)?;
            let old = Version::parse(&installed.version)?;
            let new = Version::parse(&incoming.version)?;
            if new < old {
                bail!(
                    "refusing to downgrade pack `{}` from {} to {}",
                    pack_id,
                    old,
                    new
                );
            }
            if new == old {
                if incoming.files != installed.files {
                    if !args.force {
                        bail!(
                            "pack `{}` version {} changed content; versions are immutable — publish a newer version, or pass --force to migrate a v1 pack to v2 at the same version",
                            pack_id,
                            new
                        );
                    }
                    replace(project_root, &mut config, index, &incoming, &files)?;
                    (
                        "reinstalled",
                        vec![
                            "same-version replacement; review the pack diff and project overrides"
                                .to_owned(),
                            "run `base check && base sync`".to_owned(),
                            "commit the migrated pack, config, and regenerated surfaces together"
                                .to_owned(),
                        ],
                    )
                } else {
                    incoming.source = installed.source;
                    incoming.git_ref = installed.git_ref;
                    (
                        "unchanged",
                        vec!["installed pack already matches the library version".to_owned()],
                    )
                }
            } else {
                replace(project_root, &mut config, index, &incoming, &files)?;
                (
                    "upgraded",
                    vec![
                        "run `base check && base sync`".to_owned(),
                        "review changed policy and verifier commands before enabling generated hooks"
                            .to_owned(),
                        "review the pack diff and project overrides before committing".to_owned(),
                        "commit the upgraded pack, config, and regenerated surfaces together"
                            .to_owned(),
                    ],
                )
            }
        }
        _ => unreachable!("handled above"),
    };

    let report = AdoptReport {
        pack: incoming.id,
        version: incoming.version,
        action,
        root: format!(".base/packs/{}", pack_id),
        source: incoming.source,
        git_ref: incoming.git_ref,
        files: incoming.files.keys().cloned().collect(),
        follow_ups,
    };
    if json {
        print_json(&report)
    } else {
        println!(
            "{} pack `{}` version {} ({} files at {})",
            report.action,
            report.pack,
            report.version,
            report.files.len(),
            report.root
        );
        for follow_up in &report.follow_ups {
            println!("  - {follow_up}");
        }
        Ok(())
    }
}

fn check_updates(project_root: &Path, config: &Config, args: &AdoptArgs, json: bool) -> Result<()> {
    let targets: Vec<&PackRecord> = if let Some(pack_id) = &args.pack {
        validate_id(pack_id, "pack")?;
        let Some(installed) = config.packs.iter().find(|p| &p.id == pack_id) else {
            bail!("pack `{pack_id}` is not adopted; omit --check-updates to adopt it");
        };
        vec![installed]
    } else {
        config.packs.iter().collect()
    };

    let needs_global = targets
        .iter()
        .any(|p| args.from.is_none() && p.source.is_none());
    let home = if needs_global {
        Some(base_home()?)
    } else {
        None
    };
    let _global_lock = match &home {
        Some(h) => Some(RepositoryLock::global(h, LockMode::Shared)?),
        None => None,
    };

    let mut temp_dirs = Vec::new();
    let mut git_cache: BTreeMap<(String, Option<String>), PathBuf> = BTreeMap::new();
    let mut entries = Vec::with_capacity(targets.len());

    if args.git_ref.is_some()
        && args.from.is_none()
        && (targets.is_empty() || targets.iter().all(|p| p.source.is_none()))
    {
        bail!("--ref requires `--from <SOURCE>` or an adopted pack with a recorded `source`");
    }

    let normalized_cli_from = match &args.from {
        Some(from) => Some(canonicalize_local_source(from)?),
        None => None,
    };

    for installed in targets {
        let source_override = normalized_cli_from
            .as_deref()
            .or(installed.source.as_deref());
        let check_ref = if source_override.is_some() {
            args.git_ref.as_deref().or(installed.git_ref.as_deref())
        } else {
            None
        };
        let source_label = source_override.unwrap_or("global-library").to_owned();

        let source_root_res: Result<PathBuf> = if let Some(src) = source_override {
            let src_canon = canonicalize_local_source(src)?;
            resolve_external_pack_cached(
                &src_canon,
                check_ref,
                &installed.id,
                &mut temp_dirs,
                &mut git_cache,
            )
        } else {
            let h = home.as_ref().expect("home loaded");
            let root = pack::library_root(h, &installed.id);
            if !root.is_dir() {
                Err(anyhow::anyhow!(
                    "pack `{}` was not found in global library {}",
                    installed.id,
                    h.join("canon/packs").display()
                ))
            } else {
                Ok(root)
            }
        };

        let incoming_res: Result<PackRecord> = source_root_res.and_then(|source_root| {
            if source_override.is_some() {
                reject_pack_symlinks(&source_root, &installed.id)?;
                Canon::load_pack_dir(&source_root, &installed.id).with_context(|| {
                    format!("pack `{}` failed canonical validation", installed.id)
                })?;
            }
            pack::build_record(&source_root)
        });

        match incoming_res {
            Ok(incoming) => {
                let local_ok = pack::verify_installed(project_root, installed).is_ok();
                let old_ver = Version::parse(&installed.version)?;
                let new_ver = Version::parse(&incoming.version)?;
                let (status, available_version, upgrade_command, note) = if new_ver > old_ver {
                    let mut cmd = format!("base adopt {} --upgrade", installed.id);
                    if let Some(src) = &args.from {
                        cmd.push_str(&format!(" --from {}", format_cli_arg(src)));
                    }
                    if let Some(r) = check_ref {
                        cmd.push_str(&format!(" --ref {}", format_cli_arg(r)));
                    }
                    (
                        "update-available",
                        Some(incoming.version.clone()),
                        Some(cmd),
                        (!local_ok).then(|| "installed pack files have local drift".to_owned()),
                    )
                } else if !local_ok {
                    (
                        "local-modified",
                        Some(incoming.version.clone()),
                        None,
                        Some(
                            "installed pack files differ from recorded SHA-256 checksums"
                                .to_owned(),
                        ),
                    )
                } else if new_ver < old_ver {
                    (
                        "older-in-source",
                        Some(incoming.version.clone()),
                        None,
                        Some(format!(
                            "source version {} is older than installed {}",
                            incoming.version, installed.version
                        )),
                    )
                } else if incoming.files != installed.files {
                    (
                        "content-changed-same-version",
                        Some(incoming.version.clone()),
                        None,
                        Some(format!(
                            "source files changed without bumping version {}",
                            incoming.version
                        )),
                    )
                } else {
                    ("up-to-date", Some(incoming.version.clone()), None, None)
                };
                entries.push(PackUpdateEntry {
                    pack: installed.id.clone(),
                    installed_version: installed.version.clone(),
                    available_version,
                    status,
                    source: source_label,
                    git_ref: check_ref.map(str::to_owned),
                    upgrade_command,
                    note,
                });
            }
            Err(err) => {
                if args.pack.is_some() {
                    return Err(err);
                }
                entries.push(PackUpdateEntry {
                    pack: installed.id.clone(),
                    installed_version: installed.version.clone(),
                    available_version: None,
                    status: "error",
                    source: source_label,
                    git_ref: check_ref.map(str::to_owned),
                    upgrade_command: None,
                    note: Some(err.to_string()),
                });
            }
        }
    }

    let updates_available = entries
        .iter()
        .filter(|e| e.status == "update-available")
        .count();
    let report = PackUpdateReport {
        checked: entries.len(),
        updates_available,
        packs: entries,
    };

    if json {
        return print_json(&report);
    }
    if report.packs.is_empty() {
        println!("no adopted packs");
        return Ok(());
    }
    println!(
        "{:<22} {:<10} {:<10} {:<26} SOURCE",
        "PACK", "INSTALLED", "AVAILABLE", "STATUS"
    );
    for entry in &report.packs {
        println!(
            "{:<22} {:<10} {:<10} {:<26} {}",
            entry.pack,
            entry.installed_version,
            entry.available_version.as_deref().unwrap_or("-"),
            entry.status,
            entry.source
        );
        if let Some(cmd) = &entry.upgrade_command {
            println!("  upgrade: {cmd}");
        }
        if let Some(note) = &entry.note {
            println!("  note: {note}");
        }
    }
    Ok(())
}

/// Adopt a pack without printing, or report the already-installed version.
/// The caller holds the project-exclusive lock; the shared global-library
/// lock is taken here, matching `run`'s ordering.
pub(super) fn ensure(project_root: &Path, pack_id: &str) -> Result<(&'static str, String)> {
    let mut config = Config::load(project_root)?;
    if let Some(record) = config.packs.iter().find(|item| item.id == pack_id) {
        return Ok(("unchanged", record.version.clone()));
    }
    let home = base_home()?;
    let packs_root = home.join("canon").join("packs");
    let _global_lock = RepositoryLock::global(&home, LockMode::Shared)?;
    let source_root = pack::library_root(&home, pack_id);
    if !source_root.is_dir() {
        bail!(
            "no pack `{}` in {}; {}",
            pack_id,
            packs_root.display(),
            available_packs(&packs_root)
        );
    }
    let incoming = pack::build_record(&source_root)?;
    if incoming.id != pack_id {
        bail!(
            "pack folder `{}` contains manifest id `{}`",
            pack_id,
            incoming.id
        );
    }
    let files = pack::collect_files(&source_root)?;
    install_new(project_root, &mut config, &incoming, &files)?;
    Ok(("adopted", incoming.version))
}

fn install_new(
    project_root: &Path,
    config: &mut Config,
    record: &PackRecord,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, ".base/packs")?
    {
        bail!("refusing to adopt pack into symlink/reparse point `{at}`");
    }
    let destination = pack::installed_root(project_root, &record.id);
    match fs::symlink_metadata(&destination) {
        Ok(meta) if crate::integrity::is_link_or_reparse_point(&meta) => {
            bail!(
                "refusing to adopt pack over symlink/reparse point at {}",
                destination.display()
            );
        }
        Ok(_) => {
            bail!(
                "unmanaged pack directory already exists at {}; move it or add a matching config record deliberately",
                destination.display()
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", destination.display()));
        }
    }
    let staged = stage(project_root, &record.id, files)?;
    fs::rename(&staged, &destination).with_context(|| {
        format!(
            "cannot install staged pack {} at {}",
            staged.display(),
            destination.display()
        )
    })?;
    config.packs.push(record.clone());
    if let Err(error) = config.save(project_root) {
        let _ = fs::rename(&destination, &staged);
        let _ = fs::remove_dir_all(&staged);
        config.packs.pop();
        return Err(error).context("pack files were rolled back after config save failed");
    }
    Ok(())
}

fn replace(
    project_root: &Path,
    config: &mut Config,
    index: usize,
    record: &PackRecord,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, ".base/packs")?
    {
        bail!("refusing to upgrade pack inside symlink/reparse point `{at}`");
    }
    let destination = pack::installed_root(project_root, &record.id);
    let staged = stage(project_root, &record.id, files)?;
    let backup = temporary_path(project_root, &format!("backup-{}", record.id));
    fs::rename(&destination, &backup)
        .with_context(|| format!("cannot stage current pack at {}", backup.display()))?;
    if let Err(error) = fs::rename(&staged, &destination) {
        let _ = fs::rename(&backup, &destination);
        let _ = fs::remove_dir_all(&staged);
        return Err(error).context("cannot activate upgraded pack; current pack was restored");
    }
    let previous = std::mem::replace(&mut config.packs[index], record.clone());
    if let Err(error) = config.save(project_root) {
        let _ = fs::remove_dir_all(&destination);
        let _ = fs::rename(&backup, &destination);
        config.packs[index] = previous;
        return Err(error).context("upgraded pack was rolled back after config save failed");
    }
    fs::remove_dir_all(&backup)
        .with_context(|| format!("cannot remove pack upgrade backup {}", backup.display()))?;
    Ok(())
}

fn stage(project_root: &Path, id: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<PathBuf> {
    let root = temporary_path(project_root, &format!("stage-{id}"));
    fs::create_dir_all(&root)
        .with_context(|| format!("cannot create staged pack {}", root.display()))?;
    let result = (|| {
        for (relative, content) in files {
            let destination = root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("cannot create {}", parent.display()))?;
            }
            fs::write(&destination, content)
                .with_context(|| format!("cannot write {}", destination.display()))?;
        }
        Ok::<(), anyhow::Error>(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&root);
        return Err(error);
    }
    Ok(root)
}

fn temporary_path(project_root: &Path, label: &str) -> PathBuf {
    project_root.join(".base").join("packs").join(format!(
        ".base-{label}-{}-{}",
        std::process::id(),
        Utc::now().timestamp_millis()
    ))
}

fn available_packs(packs_root: &Path) -> String {
    let mut packs: Vec<String> = fs::read_dir(packs_root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    packs.sort();
    if packs.is_empty() {
        "no packs installed".to_owned()
    } else {
        format!("available packs: {}", packs.join(", "))
    }
}

fn canonicalize_local_source(source: &str) -> Result<String> {
    if source.contains("://") || source.starts_with("git@") {
        return Ok(source.to_owned());
    }
    let path = Path::new(source);
    if !path.exists() {
        return Ok(source.to_owned());
    }
    let canon = fs::canonicalize(path)
        .with_context(|| format!("cannot resolve pack source path `{source}`"))?;
    let raw = canon.to_string_lossy().into_owned();
    let cleaned = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw
    };
    Ok(cleaned)
}

fn format_cli_arg(value: &str) -> String {
    if value.chars().any(|ch| ch.is_whitespace() || ch == '"') {
        let escaped = value.replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_owned()
    }
}

fn reject_pack_symlinks(pack_root: &Path, pack_id: &str) -> Result<()> {
    let root_meta = fs::symlink_metadata(pack_root).with_context(|| {
        format!(
            "pack `{pack_id}` directory missing at {}",
            pack_root.display()
        )
    })?;
    if crate::integrity::is_link_or_reparse_point(&root_meta) {
        bail!(
            "pack `{pack_id}` directory traverses a symlink or reparse point: {}",
            pack_root.display()
        );
    }
    let manifest_path = pack_root.join("pack.md");
    let manifest_meta = fs::symlink_metadata(&manifest_path).with_context(|| {
        format!(
            "pack `{pack_id}` manifest missing at {}",
            manifest_path.display()
        )
    })?;
    if crate::integrity::is_link_or_reparse_point(&manifest_meta) || !manifest_meta.is_file() {
        bail!(
            "pack `{pack_id}` manifest traverses a symlink or is not a regular file: {}",
            manifest_path.display()
        );
    }
    Ok(())
}

fn resolve_external_pack_cached(
    source: &str,
    git_ref: Option<&str>,
    pack_id: &str,
    temp_dirs: &mut Vec<tempfile::TempDir>,
    git_cache: &mut BTreeMap<(String, Option<String>), PathBuf>,
) -> Result<PathBuf> {
    validate_id(pack_id, "pack")?;
    let candidate = Path::new(source);
    let plain_dir =
        candidate.is_dir() && !is_bare_git_repo(candidate) && !candidate.join(".git").exists();
    let (root, is_plain_dir) = if git_ref.is_none() && plain_dir {
        (candidate.to_path_buf(), true)
    } else {
        let cache_key = (source.to_owned(), git_ref.map(str::to_owned));
        let repo_root = if let Some(cached) = git_cache.get(&cache_key) {
            cached.clone()
        } else {
            let cloned =
                tempfile::tempdir().context("cannot create temporary git clone directory")?;
            fetch_git_repo(source, git_ref, cloned.path())?;
            let path = cloned.path().to_path_buf();
            temp_dirs.push(cloned);
            git_cache.insert(cache_key, path.clone());
            path
        };
        (repo_root, false)
    };

    let Some(resolved) = find_pack_in_dir(&root, pack_id) else {
        let _ = is_plain_dir;
        bail!("pack `{pack_id}` (with pack.md) was not found in `{source}`");
    };
    if resolved == root {
        reject_pack_symlinks(&resolved, pack_id)?;
        let staged = tempfile::tempdir().context("cannot create staged pack directory")?;
        stage_single_pack_root(&resolved, staged.path())?;
        let path = staged.path().to_path_buf();
        temp_dirs.push(staged);
        return Ok(path);
    }
    reject_pack_symlinks(&resolved, pack_id)?;
    Ok(resolved)
}

fn is_bare_git_repo(path: &Path) -> bool {
    path.join("HEAD").is_file() && path.join("objects").is_dir()
}

fn find_pack_in_dir(root: &Path, pack_id: &str) -> Option<PathBuf> {
    let candidates = [
        root.join("packs").join(pack_id),
        root.join("canon").join("packs").join(pack_id),
        root.join(pack_id),
        root.to_path_buf(),
    ];
    candidates
        .into_iter()
        .find(|dir| dir.join("pack.md").is_file())
}

fn validate_git_transport_source(source: &str) -> Result<()> {
    let trimmed = source.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("ext::") {
        bail!("pack source `{source}` uses disallowed git ext:: transport");
    }
    if let Some(idx) = lower.find("://") {
        let scheme = &lower[..idx];
        if !matches!(scheme, "https" | "http" | "ssh" | "file" | "git") {
            bail!("pack source `{source}` uses unsupported git protocol `{scheme}://`");
        }
    }
    Ok(())
}

fn fetch_git_repo(source: &str, git_ref: Option<&str>, dest: &Path) -> Result<()> {
    validate_pack_provenance(source, "pack source")?;
    validate_git_transport_source(source)?;
    if let Some(reference) = git_ref {
        validate_pack_provenance(reference, "pack ref")?;
        run_git(&["init", "-q", dest.to_str().context("non-UTF8 temp path")?])?;
        run_git(&[
            "-C",
            dest.to_str().unwrap(),
            "remote",
            "add",
            "--",
            "origin",
            source,
        ])?;
        run_git(&[
            "-C",
            dest.to_str().unwrap(),
            "fetch",
            "--depth",
            "1",
            "--quiet",
            "--",
            "origin",
            reference,
        ])?;
        run_git(&[
            "-C",
            dest.to_str().unwrap(),
            "checkout",
            "--quiet",
            "--detach",
            "FETCH_HEAD",
        ])?;
    } else {
        run_git(&[
            "clone",
            "--depth",
            "1",
            "--quiet",
            "--",
            source,
            dest.to_str().context("non-UTF8 temp path")?,
        ])?;
    }
    Ok(())
}

fn run_git(args: &[&str]) -> Result<()> {
    let mut cmd = Command::new("git");
    cmd.args([
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.http.allow=user",
        "-c",
        "protocol.ssh.allow=always",
        "-c",
        "protocol.file.allow=always",
    ])
    .args(args)
    .env_remove("BASE_SIGNING_KEY")
    .env("GIT_TERMINAL_PROMPT", "0");
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        cmd.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    let output = cmd
        .output()
        .context("failed to run `git`; install Git or pass a local pack path")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if stderr.is_empty() {
            bail!("git {} exited with {}", args.join(" "), output.status);
        }
        bail!("git {} failed: {stderr}", args.join(" "));
    }
    Ok(())
}

fn stage_single_pack_root(source_root: &Path, dest_root: &Path) -> Result<()> {
    const CANON_DIRS: &[&str] = &[
        "agents",
        "knowledge",
        "pipelines",
        "policies",
        "rules",
        "skills",
        "verifiers",
    ];
    fs::copy(source_root.join("pack.md"), dest_root.join("pack.md"))
        .context("cannot copy pack.md from source root")?;
    for dir in CANON_DIRS {
        let src_dir = source_root.join(dir);
        let Ok(dir_meta) = fs::symlink_metadata(&src_dir) else {
            continue;
        };
        if crate::integrity::is_link_or_reparse_point(&dir_meta) {
            bail!(
                "pack directory traverses a symlink or reparse point: {}",
                src_dir.display()
            );
        }
        if !dir_meta.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&src_dir).min_depth(1) {
            let entry = entry.with_context(|| format!("cannot walk {}", src_dir.display()))?;
            let meta = fs::symlink_metadata(entry.path())
                .with_context(|| format!("cannot stat {}", entry.path().display()))?;
            if entry.path_is_symlink() || crate::integrity::is_link_or_reparse_point(&meta) {
                bail!(
                    "pack traverses a symlink or reparse point at {}",
                    entry.path().display()
                );
            }
            let rel = entry
                .path()
                .strip_prefix(source_root)
                .expect("entry is under source_root");
            let target = dest_root.join(rel);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&target)?;
            } else if entry.file_type().is_file() {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(entry.path(), &target)
                    .with_context(|| format!("cannot copy {}", entry.path().display()))?;
            }
        }
    }
    Ok(())
}
