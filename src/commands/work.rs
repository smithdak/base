use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::canon::split_frontmatter;
use crate::cli::{WorkArgs, WorkCommand, WorkStatus, WorkVerdict};

use super::print_json;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkMeta {
    id: String,
    title: String,
    status: WorkStatus,
    #[serde(default)]
    verdict: WorkVerdict,
    created: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct WorkItem {
    #[serde(flatten)]
    meta: WorkMeta,
    path: String,
    reservation_path: Option<String>,
    body: String,
    files: Vec<String>,
}

#[derive(Debug, Serialize)]
struct WorkBoard {
    todo: Vec<WorkItem>,
    doing: Vec<WorkItem>,
    review: Vec<WorkItem>,
    done: Vec<WorkItem>,
}

struct MoveItemOpts {
    status: WorkStatus,
    verdict: Option<WorkVerdict>,
    run: Option<String>,
    require_verifier: Option<String>,
    key_file: Option<PathBuf>,
}

pub fn run(project_root: &Path, args: WorkArgs, json: bool) -> Result<()> {
    match args.command {
        WorkCommand::List { status } => list(project_root, status, json),
        WorkCommand::New {
            title,
            tags,
            criterion,
        } => new(project_root, &title, tags, criterion, json),
        WorkCommand::Show { id } => show(project_root, &id, json),
        WorkCommand::Move {
            id,
            status,
            verdict,
            run,
            require_verifier,
            key_file,
        } => move_item(
            project_root,
            &id,
            MoveItemOpts {
                status,
                verdict,
                run,
                require_verifier,
                key_file,
            },
            json,
        ),
        WorkCommand::Board => board(project_root, json),
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct WorkSummary {
    pub id: String,
    pub title: String,
    pub status: WorkStatus,
    pub verdict: WorkVerdict,
    pub created: String,
    pub run: Option<String>,
    pub path: String,
    pub reservation_path: Option<String>,
}

pub(crate) fn load_work_summaries(project_root: &Path) -> Result<Vec<WorkSummary>> {
    let items = load_items(project_root)?;
    Ok(items
        .into_iter()
        .map(|item| WorkSummary {
            id: item.meta.id,
            title: item.meta.title,
            status: item.meta.status,
            verdict: item.meta.verdict,
            created: item.meta.created,
            run: item.meta.run,
            path: item.path,
            reservation_path: item.reservation_path,
        })
        .collect())
}

pub(crate) fn validate(project_root: &Path) -> Result<()> {
    load_items(project_root).map(|_| ())
}

pub(crate) fn validate_work_id(id: &str) -> Result<()> {
    let valid = id.len() == 6
        && id.starts_with("W-")
        && id[2..].bytes().all(|byte| byte.is_ascii_digit())
        && id != "W-0000";
    if !valid {
        bail!("invalid work item id `{id}`; expected W-0001 through W-9999");
    }
    Ok(())
}

fn validate_work_state(meta: &WorkMeta) -> Result<()> {
    match (meta.status, meta.verdict) {
        (WorkStatus::Done, WorkVerdict::Pass | WorkVerdict::Fail)
        | (WorkStatus::Todo | WorkStatus::Doing | WorkStatus::Review, WorkVerdict::Pending) => {
            Ok(())
        }
        (WorkStatus::Done, WorkVerdict::Pending) => bail!(
            "work item `{}` with status done requires verdict pass|fail",
            meta.id
        ),
        (status, WorkVerdict::Pass | WorkVerdict::Fail) => bail!(
            "work item `{}` with status {status} must have verdict pending; pass|fail only applies to done",
            meta.id
        ),
    }
}

fn list(project_root: &Path, status: Option<WorkStatus>, json: bool) -> Result<()> {
    let mut items = load_items(project_root)?;
    if let Some(status) = status {
        items.retain(|item| item.meta.status == status);
    }
    if json {
        return print_json(&items);
    }
    if items.is_empty() {
        println!("no work items");
        return Ok(());
    }
    println!(
        "{:<8} {:<8} {:<8} {:<12} TITLE",
        "ID", "STATUS", "VERDICT", "CREATED"
    );
    for item in items {
        println!(
            "{:<8} {:<8} {:<8} {:<12} {}",
            item.meta.id, item.meta.status, item.meta.verdict, item.meta.created, item.meta.title
        );
    }
    Ok(())
}

fn new(
    project_root: &Path,
    title: &str,
    tags: Vec<String>,
    criteria: Vec<String>,
    json: bool,
) -> Result<()> {
    let title = title.trim();
    if title.is_empty() {
        bail!("work-item title cannot be empty");
    }

    let items = load_items(project_root)?;
    let work_directory = project_root.join(".base/work");
    let slug = slugify(title);
    fs::create_dir_all(&work_directory)
        .with_context(|| format!("cannot create {}", work_directory.display()))?;
    let (id, folder_name, reservation) = reserve_work_id(&items, &work_directory, &slug)?;
    let folder = work_directory.join(&folder_name);
    if let Err(error) = fs::create_dir(&folder) {
        let _ = fs::remove_file(&reservation);
        return Err(error)
            .with_context(|| format!("cannot create work-item folder {}", folder.display()));
    }
    let path = folder.join("item.md");

    let criteria: Vec<String> = criteria
        .into_iter()
        .map(|criterion| criterion.trim().to_owned())
        .filter(|criterion| !criterion.is_empty())
        .collect();
    let mut body = format!("# {title}\n\n## Acceptance Criteria");
    if !criteria.is_empty() {
        body.push('\n');
    }
    for criterion in criteria {
        body.push_str("\n- [ ] ");
        body.push_str(&criterion);
    }

    let item = WorkItem {
        meta: WorkMeta {
            id,
            title: title.to_owned(),
            status: WorkStatus::Todo,
            verdict: WorkVerdict::Pending,
            created: Utc::now().date_naive().to_string(),
            tags: tags
                .into_iter()
                .map(|tag| tag.trim().to_owned())
                .filter(|tag| !tag.is_empty())
                .collect(),
            run: None,
        },
        path: relative(project_root, &path),
        reservation_path: Some(relative(project_root, &reservation)),
        body,
        files: Vec::new(),
    };
    if let Err(error) = write_item(project_root, &item) {
        let _ = fs::remove_dir(&folder);
        let _ = fs::remove_file(&reservation);
        return Err(error);
    }

    if json {
        print_json(&item)
    } else {
        println!("created {} at {}", item.meta.id, item.path);
        Ok(())
    }
}

fn show(project_root: &Path, id: &str, json: bool) -> Result<()> {
    let items = load_items(project_root)?;
    let item = find_item(&items, id)?;
    if json {
        print_json(item)
    } else {
        println!("{}", fs::read_to_string(project_root.join(&item.path))?);
        Ok(())
    }
}

fn move_item(project_root: &Path, id: &str, opts: MoveItemOpts, json: bool) -> Result<()> {
    let MoveItemOpts {
        status,
        verdict,
        run,
        require_verifier,
        key_file,
    } = opts;
    if let Some(run_slug) = &run {
        super::validate_run_slug(run_slug)?;
        match crate::integrity::probe_relative_path(
            project_root,
            &format!(".base/runs/{run_slug}"),
        )? {
            crate::integrity::RelativePathState::RegularDir => {}
            crate::integrity::RelativePathState::Missing => {
                bail!("no run folder at .base/runs/{run_slug}");
            }
            crate::integrity::RelativePathState::LinkOrReparse(at) => {
                bail!("run path `{at}` traverses a symlink or reparse point");
            }
            crate::integrity::RelativePathState::RegularFile
            | crate::integrity::RelativePathState::Other => {
                bail!("run path `.base/runs/{run_slug}` is not a directory");
            }
        }
    }
    if let Some(suite) = &require_verifier {
        crate::config::validate_id(suite, "verifier suite")?;
        if status != WorkStatus::Done {
            bail!("--require-verifier only applies when moving a work item to done");
        }
    }

    let items = load_items(project_root)?;
    let mut item = find_item(&items, id)?.clone();
    let (total, checked) = criteria_counts(&item.body).with_context(|| {
        format!(
            "{} is missing its ## Acceptance Criteria section",
            item.meta.id
        )
    })?;
    if total == 0 {
        bail!("{} has no acceptance criteria", item.meta.id);
    }

    if status == WorkStatus::Done {
        let verdict = match verdict {
            Some(WorkVerdict::Pass | WorkVerdict::Fail) => verdict.expect("matched some verdict"),
            Some(WorkVerdict::Pending) | None => bail!(
                "moving {} to done requires --verdict pass|fail",
                item.meta.id
            ),
        };
        if verdict == WorkVerdict::Pass
            && let Some(suite) = &require_verifier
        {
            let run_slug = run
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("--require-verifier requires `--run <RUN>`"))?;
            super::verify::latest_passing_verifier_evidence_with_key_file(
                project_root,
                run_slug,
                suite,
                key_file.as_deref(),
            )?;
        }
        item.meta.verdict = verdict;
    } else if verdict.is_some() {
        bail!("--verdict only applies when moving to done");
    } else if item.meta.status == WorkStatus::Done {
        item.meta.verdict = WorkVerdict::Pending;
    }

    if let Some(run_slug) = run {
        item.meta.run = Some(run_slug);
    }
    item.meta.status = status;
    if status == WorkStatus::Done && item.meta.verdict == WorkVerdict::Pass && checked < total {
        eprintln!(
            "warning: moving {} to done with pass while {} acceptance criteria remain unchecked",
            item.meta.id,
            total - checked
        );
    }
    write_item(project_root, &item)?;

    if json {
        print_json(&item)
    } else {
        println!(
            "moved {} to {} with verdict {}",
            item.meta.id, item.meta.status, item.meta.verdict
        );
        Ok(())
    }
}

fn board(project_root: &Path, json: bool) -> Result<()> {
    let items = load_items(project_root)?;
    let mut board = WorkBoard {
        todo: Vec::new(),
        doing: Vec::new(),
        review: Vec::new(),
        done: Vec::new(),
    };
    for item in items {
        match item.meta.status {
            WorkStatus::Todo => board.todo.push(item),
            WorkStatus::Doing => board.doing.push(item),
            WorkStatus::Review => board.review.push(item),
            WorkStatus::Done => board.done.push(item),
        }
    }
    for column in [
        &mut board.todo,
        &mut board.doing,
        &mut board.review,
        &mut board.done,
    ] {
        column.sort_by(|left, right| left.meta.id.cmp(&right.meta.id));
    }

    if json {
        return print_json(&board);
    }
    if board.todo.is_empty()
        && board.doing.is_empty()
        && board.review.is_empty()
        && board.done.is_empty()
    {
        println!("no work items");
        return Ok(());
    }

    const WIDTH: usize = 19;
    println!(
        "{} | {} | {} | {}",
        cell(&format!("TODO ({})", board.todo.len()), WIDTH),
        cell(&format!("DOING ({})", board.doing.len()), WIDTH),
        cell(&format!("REVIEW ({})", board.review.len()), WIDTH),
        cell(&format!("DONE ({})", board.done.len()), WIDTH)
    );
    println!("{}", vec!["-".repeat(WIDTH); 4].join("-+-"));

    let rows = [
        board.todo.len(),
        board.doing.len(),
        board.review.len(),
        board.done.len(),
    ]
    .into_iter()
    .max()
    .unwrap_or(0);
    for row in 0..rows {
        println!(
            "{} | {} | {} | {}",
            board_cell(board.todo.get(row), false, WIDTH),
            board_cell(board.doing.get(row), false, WIDTH),
            board_cell(board.review.get(row), false, WIDTH),
            board_cell(board.done.get(row), true, WIDTH)
        );
    }
    Ok(())
}

fn board_cell(item: Option<&WorkItem>, show_verdict: bool, width: usize) -> String {
    let Some(item) = item else {
        return " ".repeat(width);
    };
    let text = if show_verdict {
        let marker = match item.meta.verdict {
            WorkVerdict::Pass => '✓',
            WorkVerdict::Fail => '✗',
            WorkVerdict::Pending => '?',
        };
        format!("{} {marker} {}", item.meta.id, item.meta.title)
    } else {
        format!("{} {}", item.meta.id, item.meta.title)
    };
    cell(&text, width)
}

fn load_items(project_root: &Path) -> Result<Vec<WorkItem>> {
    match crate::integrity::probe_relative_path(project_root, ".base/work")? {
        crate::integrity::RelativePathState::RegularDir => {}
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("work directory `{at}` is a symlink or reparse point");
        }
        _ => return Ok(Vec::new()),
    }
    let directory = project_root.join(".base/work");

    let mut paths: Vec<PathBuf> = fs::read_dir(&directory)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();

    let mut items = Vec::new();
    let mut ids = BTreeMap::<String, String>::new();
    for path in paths {
        let dir_meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if crate::integrity::is_link_or_reparse_point(&dir_meta) {
            bail!(
                "work-item directory {} is a symlink or reparse point",
                relative(project_root, &path)
            );
        }
        if dir_meta.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) == Some(".ids") {
                continue;
            }
            let item_path = path.join("item.md");
            let item_meta = match fs::symlink_metadata(&item_path) {
                Ok(meta) => meta,
                Err(_) => {
                    eprintln!(
                        "warning: ignoring work directory without item.md {}",
                        relative(project_root, &path)
                    );
                    continue;
                }
            };
            if crate::integrity::is_link_or_reparse_point(&item_meta) || !item_meta.is_file() {
                bail!(
                    "work-item file {} is not a regular non-symlink file",
                    relative(project_root, &item_path)
                );
            }
            let source = crate::integrity::read_to_string_no_link(&item_path)
                .with_context(|| format!("cannot read work item {}", item_path.display()))?;
            let (frontmatter, body) = split_frontmatter(&source)
                .with_context(|| format!("invalid work item {}", item_path.display()))?;
            let meta: WorkMeta = serde_yaml::from_str(frontmatter)
                .with_context(|| format!("invalid work metadata {}", item_path.display()))?;
            validate_work_id(&meta.id)?;
            validate_work_state(&meta)?;
            let folder_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .context("work-item folder name is not valid UTF-8")?;
            if folder_name != meta.id && !folder_name.starts_with(&format!("{}-", meta.id)) {
                bail!(
                    "work-item folder `{folder_name}` does not match metadata ID `{}`",
                    meta.id
                );
            }
            let normalized_id = meta.id.to_ascii_lowercase();
            let item_relative = relative(project_root, &item_path);
            if let Some(existing) = ids.insert(normalized_id, item_relative.clone()) {
                bail!(
                    "duplicate work-item ID `{}` in {} and {}",
                    meta.id,
                    existing,
                    item_relative
                );
            }
            let mut files = Vec::new();
            for entry in WalkDir::new(&path).follow_links(false).min_depth(1) {
                let entry = entry
                    .with_context(|| format!("cannot walk work item folder {}", path.display()))?;
                let meta = fs::symlink_metadata(entry.path())
                    .with_context(|| format!("cannot stat {}", entry.path().display()))?;
                if crate::integrity::is_link_or_reparse_point(&meta) {
                    bail!(
                        "work-item entry {} is a symlink or reparse point",
                        relative(project_root, entry.path())
                    );
                }
                if meta.is_file() && entry.path() != item_path {
                    files.push(relative(project_root, entry.path()));
                }
            }
            files.sort();
            items.push(WorkItem {
                reservation_path: work_reservation(project_root, &directory, &meta, &path)?,
                meta,
                path: relative(project_root, &item_path),
                body: body.to_owned(),
                files,
            });
        } else if path.file_name().and_then(|name| name.to_str()) == Some(".gitkeep") {
            continue;
        } else if path.extension().and_then(|value| value.to_str()) == Some("md") {
            eprintln!(
                "warning: ignoring legacy work file {}",
                relative(project_root, &path)
            );
        }
    }
    items.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(items)
}

fn work_reservation(
    project_root: &Path,
    work_directory: &Path,
    meta: &WorkMeta,
    item_directory: &Path,
) -> Result<Option<String>> {
    let rel = format!(".base/work/.ids/{}", meta.id);
    match crate::integrity::probe_relative_path(project_root, &rel)? {
        crate::integrity::RelativePathState::RegularFile => {}
        crate::integrity::RelativePathState::LinkOrReparse(at) => {
            bail!("work-item reservation `{at}` traverses a symlink or reparse point");
        }
        _ => return Ok(None),
    }
    let reservation = work_directory.join(".ids").join(&meta.id);
    let expected = item_directory
        .file_name()
        .and_then(|name| name.to_str())
        .context("work-item folder name is not valid UTF-8")?;
    let recorded = crate::integrity::read_to_string_no_link(&reservation)
        .with_context(|| format!("cannot read {}", reservation.display()))?;
    if recorded.trim() != expected {
        bail!(
            "work-item reservation {} points to `{}`, expected `{expected}`",
            relative(project_root, &reservation),
            recorded.trim()
        );
    }
    Ok(Some(relative(project_root, &reservation)))
}

fn find_item<'a>(items: &'a [WorkItem], id: &str) -> Result<&'a WorkItem> {
    let normalized = id.trim().to_ascii_lowercase();
    items
        .iter()
        .find(|item| {
            item.meta.id.to_ascii_lowercase() == normalized
                || Path::new(&item.path)
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.to_ascii_lowercase() == normalized)
        })
        .with_context(|| format!("work item `{id}` not found"))
}

fn write_item(project_root: &Path, item: &WorkItem) -> Result<()> {
    let path = project_root.join(&item.path);
    let frontmatter = serde_yaml::to_string(&item.meta)?;
    let source = format!(
        "---\n{}\n---\n\n{}\n",
        frontmatter.trim_end(),
        item.body.trim()
    );
    fs::write(&path, source).with_context(|| format!("cannot write {}", path.display()))
}

fn criteria_counts(body: &str) -> Option<(usize, usize)> {
    let mut in_section = false;
    let mut total = 0;
    let mut checked = 0;
    for line in body.lines() {
        let trimmed = line.trim();
        if !in_section {
            if trimmed.eq_ignore_ascii_case("## Acceptance Criteria") {
                in_section = true;
            }
            continue;
        }
        if trimmed.starts_with("# ") || trimmed.starts_with("## ") {
            break;
        }
        if trimmed.starts_with("- [ ]") {
            total += 1;
        } else if trimmed.starts_with("- [x]") || trimmed.starts_with("- [X]") {
            total += 1;
            checked += 1;
        }
    }
    in_section.then_some((total, checked))
}

fn next_work_number(items: &[WorkItem], work_directory: &Path) -> Result<u32> {
    let mut maximum = items
        .iter()
        .filter_map(|item| work_number(&item.meta.id))
        .max()
        .unwrap_or(0);
    if work_directory.is_dir() {
        for entry in fs::read_dir(work_directory)? {
            let entry = entry?;
            if entry.path().is_dir()
                && let Some(number) = entry.file_name().to_str().and_then(work_number)
            {
                maximum = maximum.max(number);
            }
        }
        let reservations = work_directory.join(".ids");
        if reservations.is_dir() {
            for entry in fs::read_dir(reservations)? {
                let entry = entry?;
                if let Some(number) = entry.file_name().to_str().and_then(work_number) {
                    maximum = maximum.max(number);
                }
            }
        }
    }
    let next = maximum
        .checked_add(1)
        .context("work-item ID space exhausted")?;
    if next > 9999 {
        bail!("work-item ID space exhausted at W-9999");
    }
    Ok(next)
}

fn reserve_work_id(
    items: &[WorkItem],
    work_directory: &Path,
    slug: &str,
) -> Result<(String, String, PathBuf)> {
    let reservations = work_directory.join(".ids");
    fs::create_dir_all(&reservations)
        .with_context(|| format!("cannot create {}", reservations.display()))?;
    let mut number = next_work_number(items, work_directory)?;
    loop {
        let id = format!("W-{number:04}");
        let folder_name = if slug.is_empty() {
            id.clone()
        } else {
            format!("{id}-{slug}")
        };
        let reservation = reservations.join(&id);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&reservation)
        {
            Ok(mut file) => {
                if let Err(error) = writeln!(file, "{folder_name}") {
                    drop(file);
                    let _ = fs::remove_file(&reservation);
                    return Err(error)
                        .with_context(|| format!("cannot write {}", reservation.display()));
                }
                if let Err(error) = file.sync_all() {
                    drop(file);
                    let _ = fs::remove_file(&reservation);
                    return Err(error)
                        .with_context(|| format!("cannot sync {}", reservation.display()));
                }
                return Ok((id, folder_name, reservation));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                number = number
                    .checked_add(1)
                    .context("work-item ID space exhausted")?;
                if number > 9999 {
                    bail!("work-item ID space exhausted at W-9999");
                }
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot reserve {}", reservation.display()));
            }
        }
    }
}

fn work_number(value: &str) -> Option<u32> {
    let digits: String = value
        .strip_prefix("W-")?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (!digits.is_empty()).then(|| digits.parse().ok()).flatten()
}

fn cell(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count > width {
        let mut truncated: String = text.chars().take(width - 1).collect();
        truncated.push('…');
        truncated
    } else {
        format!("{text}{}", " ".repeat(width - count))
    }
}

fn slugify(value: &str) -> String {
    let mut output = String::new();
    let mut pending_hyphen = false;
    for character in value.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            if pending_hyphen && !output.is_empty() {
                output.push('-');
            }
            pending_hyphen = false;
            output.push(character);
        } else {
            pending_hyphen = true;
        }
    }
    output.truncate(
        output
            .char_indices()
            .nth(48)
            .map_or(output.len(), |(index, _)| index),
    );
    output.trim_end_matches('-').to_owned()
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_safe_slugs() {
        assert_eq!(slugify("Fix: Auth / Retry"), "fix-auth-retry");
    }

    #[test]
    fn work_ids_stay_inside_the_four_digit_contract() {
        assert!(validate_work_id("W-0001").is_ok());
        for invalid in ["W-0000", "W-10000", "w-0001", "W-001A"] {
            assert!(validate_work_id(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn criteria_counts_only_the_acceptance_section() {
        let body = "# Item\n\n## acceptance criteria\n- [ ] one\n  - [x] two\n- [X] three\n### Detail\n- [ ] four\n## Evidence\n- [x] ignored\n";
        assert_eq!(criteria_counts(body), Some((4, 2)));
        assert_eq!(criteria_counts("# Item"), None);
        assert_eq!(
            criteria_counts("## Acceptance Criteria\nNothing yet"),
            Some((0, 0))
        );
    }

    #[test]
    fn board_cells_truncate_multibyte_text_by_character() {
        assert_eq!(cell("éééé", 3), "éé…");
        assert_eq!(cell("✓", 3), "✓  ");
        assert_eq!(cell("anything", 0), "");
    }
}
