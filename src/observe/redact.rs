//! Redaction and size capping for `base.event/v1` (CONTRACT §2.3–§2.4).

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use super::event::Event;

pub const MAX_EVENT_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redaction {
    Keep,
    Drop,
}

pub struct Redactor<'a> {
    pub project_root: &'a Path,
    pub deny_paths: &'a [String],
}

impl Redactor<'_> {
    pub fn apply(&self, event: &mut Event) -> Result<Redaction> {
        if event.kind == "session.tool"
            && let Some(value) = event.attrs.get("path").cloned()
        {
            // Fail closed: a non-string path cannot be matched against deny globs, so it is dropped
            // rather than preserved verbatim.
            let Value::String(raw) = value else {
                return Ok(Redaction::Drop);
            };
            if !raw.is_empty() {
                match crate::integrity::normalize_repo_path(&raw, Some(self.project_root)) {
                    Some(relative) => {
                        if self
                            .deny_paths
                            .iter()
                            .any(|pattern| crate::integrity::glob_match(pattern, &relative))
                        {
                            return Ok(Redaction::Drop);
                        }
                        event
                            .attrs
                            .insert("path".to_owned(), Value::String(relative));
                    }
                    None => {
                        event
                            .attrs
                            .insert("path".to_owned(), Value::String("<external>".to_owned()));
                    }
                }
            }
        }
        self.fit(event)
    }

    fn fit(&self, event: &mut Event) -> Result<Redaction> {
        if encoded_len(event)? <= MAX_EVENT_BYTES {
            return Ok(Redaction::Keep);
        }
        for key in [
            "duration_ms",
            "rule_id",
            "path",
            "runner",
            "tier",
            "policy_sha256",
            "receipt_sha256",
            "usd",
        ] {
            event.attrs.remove(key);
            event.truncated = Some(true);
            if encoded_len(event)? <= MAX_EVENT_BYTES {
                return Ok(Redaction::Keep);
            }
        }
        Ok(Redaction::Drop)
    }
}

fn encoded_len(event: &Event) -> Result<usize> {
    Ok(serde_json::to_vec(event)
        .context("cannot encode event for size check")?
        .len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool_event(path: &str) -> Event {
        Event {
            schema: super::super::event::SCHEMA.to_owned(),
            id: String::new(),
            ts: "2026-12-02T15:04:05.123Z".to_owned(),
            kind: "session.tool".to_owned(),
            session: None,
            run: None,
            work_item: None,
            harness: None,
            target: None,
            truncated: None,
            attrs: match json!({"tool":"Write","capability":"fs.write","decision":"allow","path":path})
            {
                Value::Object(map) => map,
                _ => unreachable!(),
            },
        }
    }

    #[test]
    fn external_paths_collapse_and_denied_paths_drop() {
        let root = tempfile::tempdir().unwrap();
        let denial = vec![".env".to_owned()];
        let redactor = Redactor {
            project_root: root.path(),
            deny_paths: &denial,
        };

        let mut inside = tool_event("src/lib.rs");
        assert_eq!(redactor.apply(&mut inside).unwrap(), Redaction::Keep);
        assert_eq!(inside.attrs["path"], "src/lib.rs");

        let mut outside = tool_event("C:/Users/someone/secret.txt");
        assert_eq!(redactor.apply(&mut outside).unwrap(), Redaction::Keep);
        assert_eq!(outside.attrs["path"], "<external>");

        let mut denied = tool_event(".env");
        assert_eq!(redactor.apply(&mut denied).unwrap(), Redaction::Drop);
    }

    #[test]
    fn oversized_events_truncate_before_dropping() {
        let root = tempfile::tempdir().unwrap();
        let redactor = Redactor {
            project_root: root.path(),
            deny_paths: &[],
        };
        let mut event = tool_event("src/lib.rs");
        event.attrs.insert(
            "rule_id".to_owned(),
            Value::String("x".repeat(MAX_EVENT_BYTES)),
        );
        assert_eq!(redactor.apply(&mut event).unwrap(), Redaction::Keep);
        assert_eq!(event.truncated, Some(true));
        assert!(!event.attrs.contains_key("rule_id"));
    }

    #[test]
    fn attributes_are_closed_at_construction() {
        let event: Event = serde_json::from_str(
            r#"{"schema":"base.event/v1","ts":"2026-12-02T00:00:00Z","type":"session.start","attrs":{"extra":1}}"#,
        )
        .unwrap();
        assert!(event.validate().is_err());
    }
}
