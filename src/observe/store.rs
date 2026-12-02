//! Append-only observe store and spool ingestion (CONTRACT §2.4).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use super::event::{Event, compute_id};
use super::redact::{Redaction, Redactor};

#[derive(Debug, Default, Serialize)]
pub struct IngestReport {
    pub files: usize,
    pub committed: usize,
    pub duplicates: usize,
    pub dropped: usize,
    pub malformed: usize,
    pub rejected: usize,
}

pub fn ingest(
    project_root: &Path,
    deny_paths: &[String],
    since: Option<&str>,
) -> Result<IngestReport> {
    let spool = project_root.join(".base/observe/spool");
    let events_root = project_root.join(".base/observe/events");
    let mut report = IngestReport::default();
    if !spool.is_dir() {
        return Ok(report);
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&spool)
        .with_context(|| format!("cannot read {}", spool.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    files.sort();

    let redactor = Redactor {
        project_root,
        deny_paths,
    };
    let mut seen: HashMap<String, HashSet<String>> = HashMap::new();
    let mut pending: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut buffered = 0usize;

    for file in files {
        report.files += 1;
        let mut file_problems = 0usize;
        let text = fs::read_to_string(&file)
            .with_context(|| format!("cannot read spool {}", file.display()))?;
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let mut event: Event = match serde_json::from_str(line) {
                Ok(event) => event,
                Err(_) => {
                    report.malformed += 1;
                    file_problems += 1;
                    continue;
                }
            };
            if event.validate().is_err() {
                report.rejected += 1;
                file_problems += 1;
                continue;
            }
            if let Some(since) = since
                && event.date() < since
            {
                continue;
            }
            match redactor.apply(&mut event)? {
                Redaction::Drop => {
                    report.dropped += 1;
                    continue;
                }
                Redaction::Keep => {}
            }
            event.id = compute_id(&event)?;
            let date = event.date().to_owned();
            let ids = seen
                .entry(date.clone())
                .or_insert_with(|| existing_ids(&events_root, &date));
            if !ids.insert(event.id.clone()) {
                report.duplicates += 1;
                continue;
            }
            let line = serde_json::to_string(&event).context("cannot encode event")?;
            pending.entry(date).or_default().push(line);
            buffered += 1;
            report.committed += 1;
            if buffered >= 10_000 {
                flush_pending(project_root, &events_root, &mut pending)?;
                buffered = 0;
            }
        }
        // Mark the spool file consumed so a later prune cannot be undone by re-ingesting it.
        if file_problems == 0 {
            let done = file.with_extension("jsonl.done");
            let _ = fs::rename(&file, done);
        }
    }
    flush_pending(project_root, &events_root, &mut pending)?;
    Ok(report)
}

fn existing_ids(events_root: &Path, date: &str) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Ok(text) = fs::read_to_string(events_root.join(format!("{date}.jsonl"))) else {
        return ids;
    };
    for line in text.lines() {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
            && let Some(id) = value.get("id").and_then(serde_json::Value::as_str)
        {
            ids.insert(id.to_owned());
        }
    }
    ids
}

/// Append buffered lines per partition. One open/write/close per date instead of per event is the
/// difference between ~1k and tens of thousands of events per second.
fn flush_pending(
    project_root: &Path,
    events_root: &Path,
    pending: &mut BTreeMap<String, Vec<String>>,
) -> Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    for relative in [".base/observe/events"] {
        if let crate::integrity::RelativePathState::LinkOrReparse(path) =
            crate::integrity::probe_relative_path(project_root, relative)?
        {
            bail!("refusing to write observe events through a symlink/reparse point: {path}");
        }
    }
    fs::create_dir_all(events_root)
        .with_context(|| format!("cannot create {}", events_root.display()))?;
    for (date, lines) in pending.iter() {
        let relative = format!(".base/observe/events/{date}.jsonl");
        if let crate::integrity::RelativePathState::LinkOrReparse(path) =
            crate::integrity::probe_relative_path(project_root, &relative)?
        {
            bail!("refusing to write observe events through a symlink/reparse point: {path}");
        }
        let path = events_root.join(format!("{date}.jsonl"));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        let mut writer = BufWriter::new(file);
        for line in lines {
            writeln!(writer, "{line}")
                .with_context(|| format!("cannot append to {}", path.display()))?;
        }
        writer
            .flush()
            .with_context(|| format!("cannot flush {}", path.display()))?;
    }
    pending.clear();
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct PruneReport {
    pub cutoff: String,
    pub dry_run: bool,
    pub deleted: Vec<String>,
    pub receipt: String,
}

/// Delete whole event partitions strictly older than `cutoff`, and rollups for months strictly
/// before it. Never deletes the cutoff partition itself, so a mid-month retention boundary is safe.
pub fn prune(project_root: &Path, cutoff: &str, dry_run: bool) -> Result<PruneReport> {
    // chrono's `%Y-%m-%d` accepts variable-width components; require the canonical form so a
    // `date +%y-%m-%d` cutoff cannot silently compare as a string or panic on slicing.
    if cutoff.len() != 10 {
        bail!("cutoff `{cutoff}` must be YYYY-MM-DD");
    }
    let cutoff_date = chrono::NaiveDate::parse_from_str(cutoff, "%Y-%m-%d")
        .with_context(|| format!("cutoff `{cutoff}` must be YYYY-MM-DD"))?;
    let mut deleted = Vec::new();

    let events = project_root.join(".base/observe/events");
    if events.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(&events)
            .with_context(|| format!("cannot read {}", events.display()))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
            .collect();
        files.sort();
        for file in files {
            let Some(stem) = file.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let Ok(partition) = chrono::NaiveDate::parse_from_str(stem, "%Y-%m-%d") else {
                continue;
            };
            if stem.len() != 10 || partition >= cutoff_date {
                continue;
            }
            let relative = format!(".base/observe/events/{stem}.jsonl");
            if matches!(
                crate::integrity::probe_relative_path(project_root, &relative)?,
                crate::integrity::RelativePathState::LinkOrReparse(_)
            ) {
                continue;
            }
            deleted.push(relative);
            if !dry_run {
                fs::remove_file(&file)
                    .with_context(|| format!("cannot remove {}", file.display()))?;
            }
        }
    }

    let rollups = project_root.join(".base/observe/rollups");
    if rollups.is_dir() {
        let cutoff_month = cutoff_date.format("%Y-%m").to_string();
        let mut files: Vec<PathBuf> = fs::read_dir(&rollups)
            .with_context(|| format!("cannot read {}", rollups.display()))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        for file in files {
            let Some(stem) = file.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if stem.len() != 7 || stem >= cutoff_month.as_str() {
                continue;
            }
            let relative = format!(".base/observe/rollups/{stem}.json");
            if matches!(
                crate::integrity::probe_relative_path(project_root, &relative)?,
                crate::integrity::RelativePathState::LinkOrReparse(_)
            ) {
                continue;
            }
            deleted.push(relative);
            if !dry_run {
                fs::remove_file(&file)
                    .with_context(|| format!("cannot remove {}", file.display()))?;
            }
        }
    }

    let receipts = project_root.join(".base/observe/prune");
    fs::create_dir_all(&receipts)
        .with_context(|| format!("cannot create {}", receipts.display()))?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%.3fZ").to_string();
    let receipt_path = receipts.join(format!("{stamp}.json"));
    let receipt = serde_json::json!({
        "schema": "base.observe.prune/v1",
        "cutoff": cutoff,
        "dry_run": dry_run,
        "deleted": deleted,
        "generated_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
    });
    fs::write(
        &receipt_path,
        serde_json::to_string_pretty(&receipt).context("cannot encode prune receipt")?,
    )
    .with_context(|| format!("cannot write {}", receipt_path.display()))?;

    Ok(PruneReport {
        cutoff: cutoff.to_owned(),
        dry_run,
        deleted,
        receipt: format!(".base/observe/prune/{stamp}.json"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_spool(root: &Path, name: &str, lines: &[&str]) {
        let spool = root.join(".base/observe/spool");
        fs::create_dir_all(&spool).unwrap();
        fs::write(spool.join(name), lines.join("\n") + "\n").unwrap();
    }

    const TOOL: &str = r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:00.000Z","type":"session.tool","attrs":{"tool":"Write","capability":"fs.write","decision":"allow","path":"src/lib.rs"}}"#;
    const EXTERNAL: &str = r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:01.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":"C:/Users/x/y.txt"}}"#;
    const DENIED: &str = r#"{"schema":"base.event/v1","ts":"2026-12-02T10:00:02.000Z","type":"session.tool","attrs":{"tool":"Read","capability":"fs.read","decision":"allow","path":".env"}}"#;

    #[test]
    fn ingest_commits_redacts_and_deduplicates() {
        let root = tempfile::tempdir().unwrap();
        write_spool(root.path(), "s1.jsonl", &[TOOL, EXTERNAL, DENIED]);

        let first = ingest(root.path(), &[".env".to_owned()], None).unwrap();
        assert_eq!(first.committed, 2);
        assert_eq!(first.dropped, 1);

        let text =
            fs::read_to_string(root.path().join(".base/observe/events/2026-12-02.jsonl")).unwrap();
        assert!(text.contains("\"path\":\"src/lib.rs\""));
        assert!(text.contains("\"path\":\"<external>\""));
        assert!(!text.contains(".env"));
        assert_eq!(text.lines().count(), 2);
        for line in text.lines() {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            assert!(value["id"].as_str().unwrap().starts_with("sha256:"));
        }

        let second = ingest(root.path(), &[".env".to_owned()], None).unwrap();
        assert_eq!(second.files, 0, "the spool file was consumed");
        assert_eq!(second.committed, 0);
        assert_eq!(second.duplicates, 0);
    }

    #[test]
    fn malformed_and_unknown_events_are_counted_not_fatal() {
        let root = tempfile::tempdir().unwrap();
        write_spool(
            root.path(),
            "s1.jsonl",
            &[
                "{not json",
                r#"{"schema":"base.event/v1","ts":"2026-12-02T00:00:00Z","type":"nope","attrs":{}}"#,
            ],
        );
        let report = ingest(root.path(), &[], None).unwrap();
        assert_eq!(report.malformed, 1);
        assert_eq!(report.rejected, 1);
        assert_eq!(report.committed, 0);
    }

    #[test]
    fn since_skips_older_events() {
        let root = tempfile::tempdir().unwrap();
        write_spool(root.path(), "s1.jsonl", &[TOOL]);
        let report = ingest(root.path(), &[], Some("2026-12-03")).unwrap();
        assert_eq!(report.committed, 0);
    }

    #[test]
    fn prune_deletes_only_older_partitions_and_writes_a_receipt() {
        let root = tempfile::tempdir().unwrap();
        let events = root.path().join(".base/observe/events");
        fs::create_dir_all(&events).unwrap();
        fs::write(events.join("2026-01-01.jsonl"), "{}\n").unwrap();
        fs::write(events.join("2026-06-15.jsonl"), "{}\n").unwrap();

        let dry = prune(root.path(), "2026-06-01", true).unwrap();
        assert_eq!(
            dry.deleted,
            vec![".base/observe/events/2026-01-01.jsonl".to_owned()]
        );
        assert!(
            events.join("2026-01-01.jsonl").is_file(),
            "dry run must not delete"
        );
        assert!(root.path().join(&dry.receipt).is_file());

        let real = prune(root.path(), "2026-06-01", false).unwrap();
        assert_eq!(real.deleted.len(), 1);
        assert!(!events.join("2026-01-01.jsonl").exists());
        assert!(
            events.join("2026-06-15.jsonl").is_file(),
            "newer partition must survive"
        );
        assert!(root.path().join(&real.receipt).is_file());
    }

    #[test]
    fn prune_on_an_empty_store_is_receipted() {
        let root = tempfile::tempdir().unwrap();
        let report = prune(root.path(), "2026-06-01", false).unwrap();
        assert!(report.deleted.is_empty());
        assert!(root.path().join(&report.receipt).is_file());
    }
}
