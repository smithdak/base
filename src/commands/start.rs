use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::base_home;
use crate::canon::Canon;
use crate::cli::StartArgs;
use crate::config::{Config, Target};
use crate::lock::{LockMode, RepositoryLock};
use crate::templates;

use super::adopt;
use super::init;
use super::print_json;
use super::sync;
use super::work;

#[derive(Debug, Serialize)]
struct StartReport {
    root: String,
    global: GlobalStage,
    project: ProjectStage,
    pack: PackStage,
    native: NativeStage,
    #[serde(skip_serializing_if = "Option::is_none")]
    migration: Option<MigrationStage>,
    canon: CanonStage,
    sync: SyncStage,
    next: Vec<String>,
}

#[derive(Debug, Serialize)]
struct MigrationStage {
    created_agents: usize,
    created_skills: usize,
    created_rules: usize,
    archived_sources: Vec<String>,
    imported_security_rules: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unmapped_security_rules: Vec<String>,
    skipped: usize,
    deduplicated: usize,
}

#[derive(Debug, Serialize)]
struct GlobalStage {
    home: String,
    action: &'static str,
    files: usize,
}

#[derive(Debug, Serialize)]
struct ProjectStage {
    created: usize,
    replaced: usize,
    unchanged: usize,
}

#[derive(Debug, Serialize)]
struct PackStage {
    pack: String,
    version: Option<String>,
    action: &'static str,
}

#[derive(Debug, Serialize)]
struct CanonStage {
    rules: usize,
    agents: usize,
    skills: usize,
    stages: usize,
    pipelines: usize,
    policies: usize,
    verifiers: usize,
    knowledge: usize,
}

#[derive(Debug, Serialize)]
struct SyncStage {
    written: usize,
    unchanged: usize,
    removed: usize,
}

#[derive(Debug, Serialize)]
struct NativeStage {
    action: &'static str,
    found: Vec<String>,
    moved: Vec<String>,
}

pub fn run(start: &Path, args: StartArgs, json: bool) -> Result<()> {
    let root = start.to_path_buf();
    std::fs::create_dir_all(&root)
        .with_context(|| format!("cannot create project root {}", root.display()))?;
    let _lock = RepositoryLock::project(&root, LockMode::Exclusive)?;
    let home = base_home()?;

    let pre_ingestion = if args.migrate {
        Some(crate::ingest::ingest(&root)?)
    } else {
        None
    };

    let global = ensure_global_library(&home, &args.pack, args.force)?;

    let scaffolded = init::scaffold(&root, "project", templates::project_files(), args.force)?;
    if scaffolded
        .created
        .iter()
        .any(|path| path == ".base/base.toml")
        && let Some(detected_branch) = detect_default_branch(&root)
    {
        let mut initial_config = Config::load(&root)?;
        if initial_config.default_branch != detected_branch {
            initial_config.default_branch = detected_branch;
            initial_config.save(&root)?;
        }
    }
    let project = ProjectStage {
        created: scaffolded.created.len(),
        replaced: scaffolded.replaced.len(),
        unchanged: scaffolded.unchanged.len(),
    };

    let pack_stage = if args.no_pack {
        PackStage {
            pack: String::new(),
            version: None,
            action: "skipped",
        }
    } else {
        let (action, version) = adopt::ensure(&root, &args.pack)?;
        PackStage {
            pack: args.pack.clone(),
            version: Some(version),
            action,
        }
    };

    let mut config = Config::load(&root)?;
    let found = detect_foreign_surfaces(&root, &config.targets)?;
    let native_stage = if found.is_empty() {
        NativeStage {
            action: "none",
            found,
            moved: Vec::new(),
        }
    } else if args.migrate || args.migrate_native {
        let moved = migrate_surfaces(&root, &found)?;
        NativeStage {
            action: "migrated",
            found,
            moved,
        }
    } else if args.force {
        for relative in &found {
            let path = root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
            std::fs::remove_file(&path)
                .with_context(|| format!("cannot replace unowned surface {}", path.display()))?;
        }
        NativeStage {
            action: "replaced",
            found,
            moved: Vec::new(),
        }
    } else {
        bail!(
            "existing harness surface(s) {} would collide with generated output; rerun with --migrate or --migrate-native to preserve them under .base/native/, move them yourself, or use --force to replace them",
            found.join(", ")
        );
    };

    let migration_stage = if let Some(ingestion) = pre_ingestion {
        let base_canon = Canon::load(&home, &root, &config).ok();
        let options = if let Some(ref c) = base_canon {
            crate::ingest::ScaffoldOptions {
                out_canon_dir: root.join(".base/canon"),
                default_branch: config.default_branch.clone(),
                existing_pipeline_ids: c.pipelines.keys().cloned().collect(),
                existing_agent_ids: c.agents.keys().cloned().collect(),
                existing_skill_ids: c.skills.keys().cloned().collect(),
                existing_rule_ids: c.rules.keys().cloned().collect(),
            }
        } else {
            crate::ingest::ScaffoldOptions {
                out_canon_dir: root.join(".base/canon"),
                default_branch: config.default_branch.clone(),
                ..crate::ingest::ScaffoldOptions::default()
            }
        };
        let scaffold_report = crate::ingest::scaffold_canon(&root, &ingestion, &options)?;
        let imported_security_rules =
            merge_security_suggestions(&mut config, &scaffold_report.security_suggestions)?;
        if imported_security_rules > 0 {
            config.validate()?;
            config.save(&root)?;
        }

        let mut archived_sources = Vec::new();
        for rel in &scaffold_report.lifted_sources {
            if let Some(archived) = archive_migrated_path(&root, rel)? {
                archived_sources.push(archived);
            }
        }
        if let Ok(canon_after) = Canon::load(&home, &root, &config)
            && let Ok(rendered_after) = crate::render::render(&canon_after, &config)
        {
            for rel in rendered_after.keys() {
                if config.generated.contains_key(rel) || rel.starts_with(".base/") {
                    continue;
                }
                if !has_safe_non_link_ancestors(&root, rel)? {
                    continue;
                }
                let candidate = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                let Ok(meta) = std::fs::symlink_metadata(&candidate) else {
                    continue;
                };
                if crate::integrity::is_link_or_reparse_point(&meta) || !meta.is_file() {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&candidate) {
                    let is_base_generated = String::from_utf8_lossy(&bytes)
                        .lines()
                        .take(5)
                        .any(|l| l.contains("generated by base sync"));
                    if !is_base_generated && let Some(archived) = archive_migrated_path(&root, rel)?
                    {
                        archived_sources.push(archived);
                    }
                }
            }
        }

        let created_agents = scaffold_report
            .created
            .iter()
            .filter(|i| i.kind == "agent")
            .count();
        let created_skills = scaffold_report
            .created
            .iter()
            .filter(|i| i.kind == "skill")
            .count();
        let created_rules = scaffold_report
            .created
            .iter()
            .filter(|i| i.kind == "rule")
            .count();
        Some(MigrationStage {
            created_agents,
            created_skills,
            created_rules,
            archived_sources,
            imported_security_rules,
            unmapped_security_rules: scaffold_report.security_suggestions.unmapped_rules,
            skipped: scaffold_report.skipped.len(),
            deduplicated: scaffold_report.deduplicated.len(),
        })
    } else {
        None
    };

    let canon = Canon::load(&home, &root, &config)?;
    work::validate(&root)?;
    let canon_stage = CanonStage {
        rules: canon.rules.len(),
        agents: canon.agents.len(),
        skills: canon.skills.len(),
        stages: canon.stages.len(),
        pipelines: canon.pipelines.len(),
        policies: canon.policies.len(),
        verifiers: canon.verifiers.len(),
        knowledge: canon.knowledge.len(),
    };

    let synced = sync::synchronize(&root, false, args.force)?;
    let sync_stage = SyncStage {
        written: synced.written.len(),
        unchanged: synced.unchanged.len(),
        removed: synced.removed.len(),
    };

    let mut next = Vec::new();
    if pack_stage.action == "adopted" {
        next.push(
            "review the adopted pack's policy and verifier commands before enabling generated hooks"
                .to_owned(),
        );
    }
    match native_stage.action {
        "migrated" => next.push(
            "review the composed surfaces; the original bytes are preserved under .base/native/"
                .to_owned(),
        ),
        "replaced" => next.push(
            "existing harness surfaces were replaced by generated output; recover prior content from git history if needed"
                .to_owned(),
        ),
        _ => {}
    }
    if let Some(m) = &migration_stage {
        next.push(format!(
                "review lifted definitions under .base/canon/ ({} agents, {} skills, {} rules) and originals archived under .base/native/migrated/",
                m.created_agents, m.created_skills, m.created_rules
            ));
        if !m.unmapped_security_rules.is_empty() {
            next.push(format!(
                "review {} unmapped deny rule(s) manually: {}",
                m.unmapped_security_rules.len(),
                m.unmapped_security_rules.join("; ")
            ));
        }
    }
    next.push(
        "invoke the delivery pipeline from your harness: /delivery <task> (Claude Code, Cursor, Antigravity) or mention $delivery <task> / agent skill (Codex, Copilot, Gemini CLI)"
            .to_owned(),
    );
    next.push("commit .base/ and the generated surfaces together".to_owned());

    let report = StartReport {
        root: root.display().to_string(),
        global,
        project,
        pack: pack_stage,
        native: native_stage,
        migration: migration_stage,
        canon: canon_stage,
        sync: sync_stage,
        next,
    };

    if json {
        print_json(&report)
    } else {
        println!("started base at {}", report.root);
        println!(
            "  global library {}: {}",
            report.global.home, report.global.action
        );
        println!(
            "  project scaffold: {} created, {} unchanged, {} replaced",
            report.project.created, report.project.unchanged, report.project.replaced
        );
        match (&report.pack.version, report.pack.action) {
            (Some(version), action) => println!("  pack {}: {version} {action}", report.pack.pack),
            (None, action) => println!("  pack adoption: {action}"),
        }
        if report.native.action == "migrated" {
            println!(
                "  native migration: moved {} into .base/native/",
                report.native.moved.join(", ")
            );
        }
        if report.native.action == "replaced" {
            println!(
                "  native surfaces replaced: {}",
                report.native.found.join(", ")
            );
        }
        if let Some(m) = &report.migration {
            println!(
                "  canon migration: lifted {} agents, {} skills, {} rules; imported {} security rule(s); archived {} path(s) to .base/native/migrated/",
                m.created_agents,
                m.created_skills,
                m.created_rules,
                m.imported_security_rules,
                m.archived_sources.len()
            );
        }
        println!(
            "  canon valid: {} rules, {} agents, {} skills, {} stages, {} pipelines, {} policies, {} verifiers, {} knowledge entries",
            report.canon.rules,
            report.canon.agents,
            report.canon.skills,
            report.canon.stages,
            report.canon.pipelines,
            report.canon.policies,
            report.canon.verifiers,
            report.canon.knowledge
        );
        println!(
            "  sync: {} written, {} unchanged, {} removed",
            report.sync.written, report.sync.unchanged, report.sync.removed
        );
        println!("next:");
        for hint in &report.next {
            println!("  - {hint}");
        }
        Ok(())
    }
}

fn merge_security_suggestions(
    config: &mut Config,
    suggestions: &crate::ingest::ScaffoldSecuritySuggestions,
) -> Result<usize> {
    let mut added = 0usize;
    for path in &suggestions.protected_paths {
        if !config.security.protected_paths.contains(path) {
            config.security.protected_paths.push(path.clone());
            added += 1;
        }
    }
    for path in &suggestions.deny_read_paths {
        if !config.security.deny_read_paths.contains(path) {
            config.security.deny_read_paths.push(path.clone());
            added += 1;
        }
    }
    for cmd in &suggestions.deny_commands {
        if !config.security.deny_commands.contains(cmd) {
            config.security.deny_commands.push(cmd.clone());
            added += 1;
        }
    }
    Ok(added)
}

fn has_safe_non_link_ancestors(root: &Path, relative: &str) -> Result<bool> {
    let mut cur = root.to_path_buf();
    for part in Path::new(relative).components() {
        let std::path::Component::Normal(seg) = part else {
            return Ok(false);
        };
        cur.push(seg);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if crate::integrity::is_link_or_reparse_point(&meta) {
                    return Ok(false);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(true)
}

fn ensure_safe_dir_components(root: &Path, dir: &Path) -> Result<()> {
    let Ok(rel) = dir.strip_prefix(root) else {
        anyhow::bail!(
            "refusing to create directory outside root: {}",
            dir.display()
        );
    };
    let mut cur = root.to_path_buf();
    for part in rel.components() {
        let std::path::Component::Normal(seg) = part else {
            anyhow::bail!("unsafe directory component in {}", dir.display());
        };
        cur.push(seg);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if crate::integrity::is_link_or_reparse_point(&meta) || !meta.is_dir() {
                    anyhow::bail!(
                        "refusing to traverse non-directory or symlink {}",
                        cur.display()
                    );
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&cur)
                    .with_context(|| format!("cannot create {}", cur.display()))?;
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

fn archive_migrated_path(root: &Path, relative: &str) -> Result<Option<String>> {
    let normalized = relative.trim().replace('\\', "/");
    let mut clean = normalized.as_str();
    while let Some(rest) = clean.strip_prefix("./") {
        clean = rest;
    }
    if clean.is_empty()
        || clean.starts_with(".base/")
        || clean.starts_with('/')
        || clean.contains(':')
        || Path::new(clean)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Ok(None);
    }
    if !has_safe_non_link_ancestors(root, clean)? {
        return Ok(None);
    }
    let source = root.join(clean.replace('/', std::path::MAIN_SEPARATOR_STR));
    let Ok(meta) = std::fs::symlink_metadata(&source) else {
        return Ok(None);
    };
    if crate::integrity::is_link_or_reparse_point(&meta) {
        return Ok(None);
    }
    let destination_relative = format!(".base/native/migrated/{clean}");
    let destination = root.join(destination_relative.replace('/', std::path::MAIN_SEPARATOR_STR));
    if std::fs::symlink_metadata(&destination).is_ok() {
        bail!("migration backup {destination_relative} already exists; resolve `{clean}` manually");
    }
    if let Some(parent) = destination.parent() {
        ensure_safe_dir_components(root, parent)?;
    }
    std::fs::rename(&source, &destination).with_context(|| {
        format!(
            "cannot archive {} to {}",
            source.display(),
            destination.display()
        )
    })?;
    let mut cur = source.parent();
    while let Some(dir) = cur {
        if dir == root {
            break;
        }
        let Ok(mut entries) = std::fs::read_dir(dir) else {
            break;
        };
        if entries.next().is_some() || std::fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
    Ok(Some(clean.to_owned()))
}

/// Harness surfaces whose generated output would collide with pre-existing
/// files. Reuses the native-overlay table so migration and composition can
/// never disagree about the allowlist.
fn detect_foreign_surfaces(root: &Path, targets: &[Target]) -> Result<Vec<String>> {
    let owned: BTreeSet<String> = if Config::path(root).is_file() {
        Config::load(root)?.generated.keys().cloned().collect()
    } else {
        BTreeSet::new()
    };
    Ok(sync::NATIVE_OVERLAYS
        .iter()
        .filter(|(relative, overlay_targets, _)| {
            overlay_targets
                .iter()
                .any(|target| targets.contains(target))
                && !owned.contains(*relative)
        })
        .map(|(relative, _, _)| relative.to_string())
        .filter(|relative| {
            root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR))
                .is_file()
        })
        .collect())
}

/// Move recognized harness surfaces byte-preserving into `.base/native/`.
/// Existing overlays are never overwritten; the caller decides how to merge.
pub(crate) fn detect_default_branch(root: &Path) -> Option<String> {
    if let Some(remote_head) = git_symbolic_default_branch(root) {
        return Some(remote_head);
    }
    if let Some(branches) = git_local_branches(root) {
        if branches.len() == 1 {
            return Some(branches.into_iter().next().unwrap());
        }
        if branches.is_empty() {
            if let Some(head) = git_current_branch(root) {
                return Some(head);
            }
        } else if let Some(head) = git_current_branch(root)
            && matches!(head.as_str(), "main" | "master" | "trunk" | "develop")
        {
            return Some(head);
        }
    }
    git_config_value(root, &["config", "--get", "init.defaultBranch"])
}

pub(crate) fn detect_repo_default_branch(root: &Path) -> Option<String> {
    if let Some(remote_head) = git_symbolic_default_branch(root) {
        return Some(remote_head);
    }
    if let Some(branches) = git_local_branches(root) {
        if branches.len() == 1
            && matches!(
                branches[0].as_str(),
                "main" | "master" | "trunk" | "develop"
            )
        {
            return Some(branches.into_iter().next().unwrap());
        }
        if branches.is_empty()
            && let Some(head) = git_current_branch(root)
            && matches!(head.as_str(), "main" | "master" | "trunk" | "develop")
        {
            return Some(head);
        }
    }
    git_config_value(root, &["config", "--local", "--get", "init.defaultBranch"])
}

fn is_valid_detected_branch_name(name: &str) -> bool {
    name != "HEAD" && crate::config::validate_branch_name(name).is_ok()
}

fn git_config_value(root: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    is_valid_detected_branch_name(&val).then_some(val)
}

fn git_symbolic_default_branch(root: &Path) -> Option<String> {
    let raw = git_config_value(
        root,
        &["symbolic-ref", "refs/remotes/origin/HEAD", "--short"],
    )?;
    let branch = raw.strip_prefix("origin/").unwrap_or(&raw).trim();
    is_valid_detected_branch_name(branch).then(|| branch.to_owned())
}

fn git_current_branch(root: &Path) -> Option<String> {
    git_config_value(root, &["symbolic-ref", "--short", "HEAD"])
}

fn git_local_branches(root: &Path) -> Option<Vec<String>> {
    let out = std::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| is_valid_detected_branch_name(line))
            .map(str::to_owned)
            .collect(),
    )
}

fn migrate_surfaces(root: &Path, found: &[String]) -> Result<Vec<String>> {
    use std::io::Write;
    let canonical_root = std::fs::canonicalize(root)
        .with_context(|| format!("cannot canonicalize {}", root.display()))?;
    let mut staged = Vec::with_capacity(found.len());
    for relative in found {
        let source = root.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
        let destination_relative = format!(".base/native/{relative}");
        if let crate::integrity::RelativePathState::LinkOrReparse(at) =
            crate::integrity::probe_relative_path(root, &destination_relative)?
        {
            bail!("refusing to migrate native surface through symlink/reparse point `{at}`");
        }
        let destination =
            root.join(destination_relative.replace('/', std::path::MAIN_SEPARATOR_STR));
        if destination.exists() {
            bail!(
                "native overlay {destination_relative} already exists; merge {} into it manually",
                relative
            );
        }
        let meta = std::fs::symlink_metadata(&source)
            .with_context(|| format!("cannot inspect {}", source.display()))?;
        let bytes = if crate::integrity::is_link_or_reparse_point(&meta) {
            let resolved = std::fs::canonicalize(&source).with_context(|| {
                format!(
                    "cannot resolve migrated symlink surface {}",
                    source.display()
                )
            })?;
            if !resolved.starts_with(&canonical_root) {
                bail!(
                    "refusing to migrate symlink surface {} pointing outside project root",
                    source.display()
                );
            }
            let target_meta = std::fs::metadata(&resolved)
                .with_context(|| format!("cannot inspect symlink target {}", resolved.display()))?;
            if !target_meta.is_file() {
                bail!(
                    "refusing to migrate non-regular symlink surface {}",
                    source.display()
                );
            }
            std::fs::read(&resolved).with_context(|| {
                format!("cannot read migrated symlink target {}", resolved.display())
            })?
        } else if meta.is_file() {
            std::fs::read(&source).with_context(|| format!("cannot read {}", source.display()))?
        } else {
            bail!(
                "refusing to migrate non-regular surface {}",
                source.display()
            );
        };
        staged.push((relative.clone(), source, destination, bytes));
    }

    let mut moved = Vec::with_capacity(staged.len());
    for (relative, source, destination, bytes) in staged {
        let parent = destination
            .parent()
            .with_context(|| format!("invalid destination {}", destination.display()))?;
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)
            .with_context(|| format!("cannot create staging file in {}", parent.display()))?;
        tmp.write_all(&bytes)
            .with_context(|| format!("cannot stage migrated {}", destination.display()))?;
        tmp.as_file()
            .sync_all()
            .with_context(|| format!("cannot sync migrated {}", destination.display()))?;
        tmp.persist_noclobber(&destination).map_err(|err| {
            anyhow::anyhow!("cannot persist {}: {}", destination.display(), err.error)
        })?;
        std::fs::remove_file(&source)
            .with_context(|| format!("cannot remove migrated source {}", source.display()))?;
        moved.push(relative);
    }
    Ok(moved)
}

/// Make the requested library pack available under BASE_HOME, scaffolding the
/// personal seed library on first use or only the missing pack afterwards.
fn ensure_global_library(home: &Path, pack: &str, force: bool) -> Result<GlobalStage> {
    let packs_root = home.join("canon").join("packs");
    if packs_root.join(pack).is_dir() {
        return Ok(GlobalStage {
            home: home.display().to_string(),
            action: "ready",
            files: 0,
        });
    }

    let all = templates::global_files();
    let prefix = format!("canon/packs/{pack}/");
    if !all.keys().any(|key| key.starts_with(&prefix)) {
        bail!(
            "no bundled library pack `{pack}`; available packs: {}",
            bundled_pack_ids(&all)
                .into_iter()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    let seed_rule = home
        .join("canon")
        .join("rules")
        .join("working-agreements.md");
    let (scope, files): (&'static str, std::collections::BTreeMap<String, String>) =
        if seed_rule.is_file() {
            (
                "global-packs",
                all.into_iter()
                    .filter(|(key, _)| key.starts_with(&prefix))
                    .collect(),
            )
        } else {
            ("global", all)
        };

    let _lock = RepositoryLock::global(home, LockMode::Exclusive)?;
    let scaffolded = init::scaffold(home, scope, files, force)?;
    Ok(GlobalStage {
        home: home.display().to_string(),
        action: "initialized",
        files: scaffolded.created.len(),
    })
}

fn bundled_pack_ids(files: &std::collections::BTreeMap<String, String>) -> Vec<String> {
    let mut ids: Vec<String> = files
        .keys()
        .filter_map(|key| key.strip_prefix("canon/packs/"))
        .map(|rest| rest.split('/').next().unwrap_or(rest).to_owned())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}
