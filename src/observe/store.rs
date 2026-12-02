//! Append-only observe store and spool ingestion (CONTRACT §2.4).

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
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

    for file in files {
        report.files += 1;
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
                    continue;
                }
            };
            if event.validate().is_err() {
                report.rejected += 1;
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
            append_event(&events_root, &date, &event)?;
            report.committed += 1;
        }
    }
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

fn append_event(events_root: &Path, date: &str, event: &Event) -> Result<()> {
    fs::create_dir_all(events_root)
        .with_context(|| format!("cannot create {}", events_root.display()))?;
    let path = events_root.join(format!("{date}.jsonl"));
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    let line = serde_json::to_string(event).context("cannot encode event")?;
    writeln!(file, "{line}").with_context(|| format!("cannot append to {}", path.display()))?;
    Ok(())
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
        assert_eq!(second.committed, 0);
        assert_eq!(second.duplicates, 2);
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
}
