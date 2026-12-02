use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::canon::split_frontmatter;
use crate::cli::{StateArgs, StateCommand};
use crate::config::{Config, validate_id};

use super::print_json;

const MAX_HANDOFF_BYTES: usize = 16 * 1024;

#[derive(Debug, Serialize)]
struct StateReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    session: Option<String>,
    current_work: Option<String>,
    item_path: Option<String>,
    active_run: Option<String>,
    handoff_path: Option<String>,
    handoff: Option<String>,
}

#[derive(Debug, Serialize)]
struct SessionListReport {
    sessions: Vec<StateReport>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffMeta {
    #[serde(rename = "work-item")]
    work_item: String,
    run: String,
}

struct ValidatedHandoff {
    source: String,
    run: String,
}

pub fn run(project_root: &Path, args: StateArgs, json: bool) -> Result<()> {
    Config::load(project_root)?;
    let session = resolve_session(args.session.as_deref())?;
    match args.command {
        StateCommand::Show => show(project_root, session.as_deref(), json, false),
        StateCommand::Context => show(project_root, session.as_deref(), json, true),
        StateCommand::Set { id, run } => {
            set(project_root, session.as_deref(), &id, run.as_deref(), json)
        }
        StateCommand::Clear => clear(project_root, session.as_deref(), json),
        StateCommand::List => list_sessions(project_root, json),
    }
}

pub(super) fn validate(project_root: &Path) -> Result<()> {
    load_for_session(project_root, None)?;
    for session in discover_sessions(project_root)? {
        load_for_session(project_root, Some(&session))?;
    }
    Ok(())
}

/// Resolve the active `(current_work, active_run)` for the given or env-selected session.
/// Used by Hook Protocol v2's `observe` session flight recorder.
pub(super) fn active_run_for_session(
    project_root: &Path,
    session: Option<&str>,
) -> Option<(Option<String>, String)> {
    let resolved = resolve_session(session).ok().flatten();
    let report = load_for_session(project_root, resolved.as_deref()).ok()?;
    let run = report.active_run?;
    Some((report.current_work, run))
}

fn resolve_session(explicit: Option<&str>) -> Result<Option<String>> {
    let raw = match explicit {
        Some(value) => Some(value.to_owned()),
        None => std::env::var("BASE_SESSION")
            .ok()
            .filter(|v| !v.trim().is_empty()),
    };
    if let Some(id) = raw {
        let trimmed = id.trim();
        validate_id(trimmed, "session")?;
        return Ok(Some(trimmed.to_owned()));
    }
    Ok(None)
}

fn session_rel_dir(session: Option<&str>) -> String {
    match session {
        Some(id) => format!(".base/state/sessions/{id}"),
        None => ".base/state".to_owned(),
    }
}

fn discover_sessions(project_root: &Path) -> Result<Vec<String>> {
    let sessions_rel = ".base/state/sessions";
    match crate::integrity::probe_relative_path(project_root, sessions_rel)? {
        crate::integrity::RelativePathState::Missing => return Ok(Vec::new()),
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("{sessions_rel} traverses a symlink or reparse point (`{at}`)");
        }
        crate::integrity::RelativePathState::RegularDir => {}
        _ => bail!("{sessions_rel} exists and is not a directory"),
    }
    let dir = project_root.join(sessions_rel);
    let mut ids = Vec::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if crate::integrity::is_link_or_reparse_point(&meta) {
            bail!(
                "session directory {} traverses a symlink or reparse point",
                path.display()
            );
        }
        if !meta.is_dir() {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            validate_id(name, "session")?;
            ids.push(name.to_owned());
        }
    }
    ids.sort();
    Ok(ids)
}

fn list_sessions(project_root: &Path, json: bool) -> Result<()> {
    let mut sessions = Vec::new();
    let default_report = load_for_session(project_root, None)?;
    if default_report.current_work.is_some() || default_report.active_run.is_some() {
        sessions.push(default_report);
    }
    for id in discover_sessions(project_root)? {
        sessions.push(load_for_session(project_root, Some(&id))?);
    }
    let report = SessionListReport { sessions };
    if json {
        return print_json(&report);
    }
    if report.sessions.is_empty() {
        println!("no active sessions");
        return Ok(());
    }
    println!(
        "{:<20} {:<10} {:<32} HANDOFF",
        "SESSION", "WORK", "ACTIVE RUN"
    );
    for s in &report.sessions {
        println!(
            "{:<20} {:<10} {:<32} {}",
            s.session.as_deref().unwrap_or("default"),
            s.current_work.as_deref().unwrap_or("none"),
            s.active_run.as_deref().unwrap_or("none"),
            s.handoff_path.as_deref().unwrap_or("none")
        );
    }
    Ok(())
}

fn show(project_root: &Path, session: Option<&str>, json: bool, context: bool) -> Result<()> {
    let report = load_for_session(project_root, session)?;
    if json {
        return print_json(&report);
    }
    if context {
        if let Some(sess) = &report.session {
            println!("base session: {sess}");
        }
        println!(
            "base state: current work = {}",
            report.current_work.as_deref().unwrap_or("none")
        );
        if let Some(path) = &report.item_path {
            println!("work item: {path}");
        }
        if let Some(run) = &report.active_run {
            println!("active run: .base/runs/{run}");
        }
        if let (Some(path), Some(handoff)) = (&report.handoff_path, &report.handoff) {
            println!("handoff ({path}):");
            println!("{handoff}");
        } else {
            println!("handoff: none");
        }
        return Ok(());
    }
    if let Some(sess) = &report.session {
        println!("session: {sess}");
    }
    println!(
        "current work: {}",
        report.current_work.as_deref().unwrap_or("none")
    );
    println!("item: {}", report.item_path.as_deref().unwrap_or("none"));
    println!(
        "active run: {}",
        report.active_run.as_deref().unwrap_or("none")
    );
    println!(
        "handoff: {}",
        report.handoff_path.as_deref().unwrap_or("none")
    );
    Ok(())
}

fn set(
    project_root: &Path,
    session: Option<&str>,
    id: &str,
    run_slug: Option<&str>,
    json: bool,
) -> Result<()> {
    super::work::validate_work_id(id)?;
    let item = find_item(project_root, id)?;
    let base_rel = session_rel_dir(session);
    validate_handoff_for(project_root, &base_rel, Some(id))?;
    if let Some(slug) = run_slug {
        super::validate_run_slug(slug)?;
        let run_rel = format!(".base/runs/{slug}");
        match crate::integrity::probe_relative_path(project_root, &run_rel)? {
            crate::integrity::RelativePathState::RegularDir => {}
            crate::integrity::RelativePathState::Missing => {
                fs::create_dir_all(project_root.join(&run_rel))
                    .with_context(|| format!("cannot create {run_rel}"))?;
            }
            crate::integrity::RelativePathState::LinkOrReparse(at) => {
                bail!("refusing to bind symlinked run `{at}`");
            }
            _ => bail!("{run_rel} exists and is not a directory"),
        }
    }
    match crate::integrity::probe_relative_path(project_root, &base_rel)? {
        crate::integrity::RelativePathState::RegularDir
        | crate::integrity::RelativePathState::Missing => {}
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("refusing to write state under symlink/reparse point `{at}`");
        }
        crate::integrity::RelativePathState::RegularFile
        | crate::integrity::RelativePathState::Other => {
            bail!("{base_rel} exists and is not a directory");
        }
    }
    let pointer_rel = format!("{base_rel}/current-work");
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, &pointer_rel)?
    {
        bail!("refusing to overwrite symlink/reparse point `{at}`");
    }
    let state = project_root.join(&base_rel);
    fs::create_dir_all(&state).with_context(|| format!("cannot create {}", state.display()))?;
    fs::write(state.join("current-work"), format!("{id}\n"))
        .with_context(|| format!("cannot write {pointer_rel}"))?;
    if let Some(slug) = run_slug {
        let run_ptr_rel = format!("{base_rel}/active-run");
        if let crate::integrity::RelativePathState::LinkOrReparse(at) =
            crate::integrity::probe_relative_path(project_root, &run_ptr_rel)?
        {
            bail!("refusing to overwrite symlink/reparse point `{at}`");
        }
        fs::write(state.join("active-run"), format!("{slug}\n"))
            .with_context(|| format!("cannot write {run_ptr_rel}"))?;
    }
    let report = load_for_session(project_root, session)?;
    if json {
        print_json(&report)
    } else {
        if let Some(sess) = session {
            println!(
                "session `{sess}` current work set to {id} ({})",
                item.strip_prefix(project_root).unwrap_or(&item).display()
            );
        } else {
            println!(
                "current work set to {id} ({})",
                item.strip_prefix(project_root).unwrap_or(&item).display()
            );
        }
        if let Some(slug) = run_slug {
            println!("active run bound to .base/runs/{slug}");
        }
        Ok(())
    }
}

fn clear(project_root: &Path, session: Option<&str>, json: bool) -> Result<()> {
    let base_rel = session_rel_dir(session);
    for file in ["current-work", "handoff.md", "active-run"] {
        let path = project_root.join(&base_rel).join(file);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("cannot remove {}", path.display()));
            }
        }
    }
    if session.is_some() {
        let dir = project_root.join(&base_rel);
        let _ = fs::remove_dir(&dir);
    }
    let report = load_for_session(project_root, session)?;
    if json {
        print_json(&report)
    } else if let Some(sess) = session {
        println!("session `{sess}` current work cleared");
        Ok(())
    } else {
        println!("current work cleared");
        Ok(())
    }
}

fn load_for_session(project_root: &Path, session: Option<&str>) -> Result<StateReport> {
    let base_rel = session_rel_dir(session);
    let pointer_rel = format!("{base_rel}/current-work");
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, &pointer_rel)?
    {
        bail!("{pointer_rel} traverses a symlink or reparse point (`{at}`)");
    }
    let current_work = if let Some(bytes) =
        crate::integrity::read_safe_relative_file(project_root, &pointer_rel)?
    {
        let raw = String::from_utf8(bytes)
            .with_context(|| format!("{pointer_rel} must be valid UTF-8"))?;
        let id = raw.trim();
        super::work::validate_work_id(id)
            .map_err(|_| anyhow::anyhow!("{pointer_rel} must contain a valid W-NNNN work id"))?;
        Some(id.to_owned())
    } else {
        None
    };
    let item_path = current_work
        .as_deref()
        .map(|id| find_item(project_root, id))
        .transpose()?
        .map(|path| relative(project_root, &path));

    let active_run_rel = format!("{base_rel}/active-run");
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, &active_run_rel)?
    {
        bail!("{active_run_rel} traverses a symlink or reparse point (`{at}`)");
    }
    let pinned_run = if let Some(bytes) =
        crate::integrity::read_safe_relative_file(project_root, &active_run_rel)?
    {
        let raw = String::from_utf8(bytes)
            .with_context(|| format!("{active_run_rel} must be valid UTF-8"))?;
        let slug = raw.trim();
        super::validate_run_slug(slug)?;
        Some(slug.to_owned())
    } else {
        None
    };

    let handoff = validate_handoff_for(project_root, &base_rel, current_work.as_deref())?;
    let active_run = pinned_run.or_else(|| handoff.as_ref().map(|h| h.run.clone()));
    let handoff_path = handoff.as_ref().map(|_| format!("{base_rel}/handoff.md"));
    Ok(StateReport {
        session: session.map(str::to_owned),
        current_work,
        item_path,
        active_run,
        handoff_path,
        handoff: handoff.map(|handoff| handoff.source),
    })
}

fn validate_handoff_for(
    project_root: &Path,
    base_rel: &str,
    current_work: Option<&str>,
) -> Result<Option<ValidatedHandoff>> {
    let handoff_rel = format!("{base_rel}/handoff.md");
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, &handoff_rel)?
    {
        bail!("{handoff_rel} traverses a symlink or reparse point (`{at}`)");
    }
    let Some(bytes) = crate::integrity::read_safe_relative_file(project_root, &handoff_rel)? else {
        return Ok(None);
    };
    let current_work = current_work.with_context(|| {
        format!(
            "{handoff_rel} exists without current work; set its work item or run `base state clear`"
        )
    })?;
    if bytes.len() > MAX_HANDOFF_BYTES {
        bail!(
            "{handoff_rel} is {} bytes; keep the session handoff at or below {} bytes",
            bytes.len(),
            MAX_HANDOFF_BYTES
        );
    }
    let source =
        String::from_utf8(bytes).with_context(|| format!("{handoff_rel} must be UTF-8"))?;
    let (frontmatter, body) = split_frontmatter(&source)
        .with_context(|| format!("{handoff_rel} must begin with YAML frontmatter"))?;
    let meta: HandoffMeta = serde_yaml::from_str(frontmatter)
        .with_context(|| format!("invalid YAML frontmatter in {handoff_rel}"))?;
    super::work::validate_work_id(&meta.work_item)?;
    if meta.work_item != current_work {
        bail!(
            "{handoff_rel} belongs to {}, but current work is {}; update the handoff before switching work items",
            meta.work_item,
            current_work
        );
    }
    super::validate_run_slug(&meta.run)?;
    let run_rel = format!(".base/runs/{}", meta.run);
    match crate::integrity::probe_relative_path(project_root, &run_rel)? {
        crate::integrity::RelativePathState::RegularDir => {}
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("{handoff_rel} references symlinked run `{at}`");
        }
        crate::integrity::RelativePathState::Missing
        | crate::integrity::RelativePathState::RegularFile
        | crate::integrity::RelativePathState::Other => {
            bail!(
                "{handoff_rel} references missing run folder .base/runs/{}",
                meta.run
            );
        }
    }
    let lines: Vec<&str> = body.lines().collect();
    let has_handoff = lines.iter().any(|line| line.trim() == "# Handoff");
    let next_action = lines
        .iter()
        .position(|line| line.trim() == "## Next action")
        .and_then(|index| {
            lines[index + 1..]
                .iter()
                .take_while(|line| !line.trim_start().starts_with('#'))
                .map(|line| line.trim())
                .find(|line| !line.is_empty())
        });
    if !has_handoff || next_action.is_none() {
        bail!("{handoff_rel} must contain `# Handoff` and a non-empty `## Next action` section");
    }
    Ok(Some(ValidatedHandoff {
        source: source.trim().to_owned(),
        run: meta.run,
    }))
}

fn find_item(project_root: &Path, id: &str) -> Result<PathBuf> {
    if let crate::integrity::RelativePathState::LinkOrReparse(at) =
        crate::integrity::probe_relative_path(project_root, ".base/work")?
    {
        bail!(".base/work traverses a symlink or reparse point (`{at}`)");
    }
    let work = project_root.join(".base/work");
    let mut matching_dirs = Vec::new();
    for entry in fs::read_dir(&work).with_context(|| format!("cannot read {}", work.display()))? {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !(name == id || name.starts_with(&format!("{id}-"))) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if crate::integrity::is_link_or_reparse_point(&meta) {
            bail!("work item `{name}` traverses a symlink or reparse point");
        }
        if !meta.is_dir() {
            continue;
        }
        let item_path = path.join("item.md");
        let Ok(item_meta) = fs::symlink_metadata(&item_path) else {
            continue;
        };
        if crate::integrity::is_link_or_reparse_point(&item_meta) {
            bail!("work item `{name}/item.md` traverses a symlink or reparse point");
        }
        if item_meta.is_file() {
            matching_dirs.push(item_path);
        }
    }
    match matching_dirs.len() {
        0 => bail!("unknown work item `{id}` under .base/work/"),
        1 => Ok(matching_dirs.remove(0)),
        _ => bail!("multiple work items match `{id}` under .base/work/"),
    }
}

fn relative(project_root: &Path, path: &Path) -> String {
    path.strip_prefix(project_root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}
