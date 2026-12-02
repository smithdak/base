//! `base.event/v1` envelope and typed attribute validation (CONTRACT §2).

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const SCHEMA: &str = "base.event/v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub schema: String,
    #[serde(default)]
    pub id: String,
    pub ts: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(default)]
    pub attrs: Map<String, Value>,
}

impl Event {
    pub fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA {
            bail!("event schema must be `{SCHEMA}`, got `{}`", self.schema);
        }
        let allowed = allowed_attrs(&self.kind)
            .with_context(|| format!("unknown event type `{}`", self.kind))?;
        for key in self.attrs.keys() {
            if !allowed.contains(&key.as_str()) {
                bail!(
                    "event `{}` has unknown attribute `{key}`; the attribute set is closed",
                    self.kind
                );
            }
        }
        chrono::DateTime::parse_from_rfc3339(&self.ts)
            .with_context(|| format!("event ts `{}` is not RFC 3339", self.ts))?;
        if self.ts.len() < 10 {
            bail!("event ts `{}` is too short", self.ts);
        }
        require_run_and_item(self)?;
        Ok(())
    }

    /// The UTC date partition for this event (`YYYY-MM-DD`).
    pub fn date(&self) -> &str {
        &self.ts[..10]
    }
}

fn require_run_and_item(event: &Event) -> Result<()> {
    let needs_run = matches!(
        event.kind.as_str(),
        "run.start"
            | "run.end"
            | "verifier.result"
            | "approval.request"
            | "approval.decision"
            | "cost.tick"
    );
    if needs_run && event.run.is_none() {
        bail!("event `{}` requires a run", event.kind);
    }
    let needs_item =
        needs_run && event.kind != "cost.tick" || matches!(event.kind.as_str(), "work.move");
    if needs_item && event.work_item.is_none() {
        bail!("event `{}` requires a work_item", event.kind);
    }
    Ok(())
}

pub fn allowed_attrs(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "session.start" => &["protocol", "base_version"],
        "session.tool" => &[
            "tool",
            "capability",
            "decision",
            "path",
            "rule_id",
            "duration_ms",
        ],
        "session.end" => &["reason"],
        "run.start" => &["pipeline", "runner"],
        "run.end" => &["outcome", "duration_ms", "receipt_sha256"],
        "verifier.result" => &[
            "suite",
            "outcome",
            "checks_total",
            "checks_failed",
            "duration_ms",
            "receipt_sha256",
        ],
        "approval.request" => &["gate", "tier"],
        "approval.decision" => &[
            "gate",
            "verdict",
            "actor",
            "tier",
            "policy_sha256",
            "receipt_sha256",
        ],
        "work.move" => &["from", "to", "verdict"],
        "cost.tick" => &["tokens_in", "tokens_out", "model", "usd", "source"],
        _ => return None,
    })
}

/// Deterministic id over the event without `id`, using sorted-key JSON (RFC 8785 subset).
pub fn compute_id(event: &Event) -> Result<String> {
    let mut copy = event.clone();
    copy.id.clear();
    let value = serde_json::to_value(&copy).context("cannot encode event")?;
    let bytes = serde_json::to_vec(&value).context("cannot canonicalize event")?;
    let mut payload = bytes;
    payload.push(b'\n');
    Ok(format!("sha256:{}", crate::integrity::digest(&payload)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Event {
        Event {
            schema: SCHEMA.to_owned(),
            id: String::new(),
            ts: "2026-12-02T15:04:05.123Z".to_owned(),
            kind: "session.tool".to_owned(),
            session: Some("v3-observe".to_owned()),
            run: None,
            work_item: None,
            harness: Some("claude".to_owned()),
            target: Some("claude".to_owned()),
            truncated: None,
            attrs: match json!({"tool":"Bash","capability":"shell.exec","decision":"deny"}) {
                Value::Object(map) => map,
                _ => unreachable!(),
            },
        }
    }

    #[test]
    fn id_is_deterministic_and_content_bound() {
        let event = sample();
        let first = compute_id(&event).unwrap();
        assert_eq!(first, compute_id(&event).unwrap());
        assert!(first.starts_with("sha256:"));
        assert_eq!(first.len(), "sha256:".len() + 64);

        let mut changed = event.clone();
        changed.attrs.insert("decision".into(), json!("allow"));
        assert_ne!(first, compute_id(&changed).unwrap());
    }

    #[test]
    fn unknown_types_and_attributes_are_rejected() {
        let mut event = sample();
        event.kind = "made.up".to_owned();
        assert!(event.validate().is_err());

        let mut event = sample();
        event.attrs.insert("secret".into(), json!("leak"));
        assert!(event.validate().is_err());
    }

    #[test]
    fn run_bound_types_require_run_and_work_item() {
        let mut event = sample();
        event.kind = "verifier.result".to_owned();
        event.attrs = Map::new();
        assert!(event.validate().is_err(), "missing run must fail");
        event.run = Some("run-slug".into());
        assert!(event.validate().is_err(), "missing work_item must fail");
        event.work_item = Some("W-0057".into());
        assert!(event.validate().is_ok());
    }
}
