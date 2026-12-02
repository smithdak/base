//! Rule and skill attribution over the observe window (W-0060).

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::canon::Canon;
use crate::capability::estimate_tokens;

use super::event::Event;
use super::metrics::Window;

pub const SCHEMA: &str = "base.attribution/v1";

#[derive(Debug, Serialize)]
pub struct RuleAttribution {
    pub id: String,
    pub scope: &'static str,
    pub tokens: usize,
    pub denials: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny_per_100_tool_events: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens_per_deny: Option<f64>,
    pub fired: bool,
}

#[derive(Debug, Serialize)]
pub struct SkillAttribution {
    pub id: String,
    pub tokens: usize,
    pub resources: usize,
    /// `base.event/v1` has no skill-activation event, so usage is reported as not instrumented
    /// rather than guessed.
    pub usage: &'static str,
}

#[derive(Debug, Serialize)]
pub struct AttributionReport {
    pub schema: &'static str,
    pub generated_at: String,
    pub window: Window,
    pub tool_events: usize,
    pub rules: Vec<RuleAttribution>,
    pub skills: Vec<SkillAttribution>,
}

pub fn compute(
    canon: &Canon,
    events: &[Event],
    window: &Window,
    selected_rule: Option<&str>,
    generated_at: String,
) -> Result<AttributionReport> {
    let mut tool_events = 0usize;
    let mut denials: BTreeMap<String, usize> = BTreeMap::new();
    for event in events {
        if event.date() < window.from.as_str() || event.date() > window.to.as_str() {
            continue;
        }
        if event.kind != "session.tool" {
            continue;
        }
        tool_events += 1;
        if event.attrs.get("decision").and_then(|value| value.as_str()) == Some("deny")
            && let Some(rule) = event.attrs.get("rule_id").and_then(|value| value.as_str())
        {
            *denials.entry(rule.to_owned()).or_default() += 1;
        }
    }

    if let Some(selected) = selected_rule
        && !canon.rules.contains_key(selected)
    {
        bail!("unknown rule `{selected}`");
    }

    let mut rules = Vec::new();
    for (id, rule) in &canon.rules {
        if !rule.source.repo_resident() {
            continue;
        }
        if let Some(selected) = selected_rule
            && selected != id
        {
            continue;
        }
        let tokens = estimate_tokens(&rule.body);
        let count = denials.get(id).copied().unwrap_or(0);
        rules.push(RuleAttribution {
            id: id.clone(),
            scope: if rule.meta.paths.is_empty() {
                "always-on"
            } else {
                "path-scoped"
            },
            tokens,
            denials: count,
            deny_per_100_tool_events: (tool_events > 0)
                .then(|| round(count as f64 / tool_events as f64 * 100.0, 4)),
            tokens_per_deny: (count > 0).then(|| round(tokens as f64 / count as f64, 1)),
            fired: count > 0,
        });
    }
    rules.sort_by(|left, right| {
        right
            .denials
            .cmp(&left.denials)
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut skills = Vec::new();
    for (id, skill) in &canon.skills {
        if !skill.source.repo_resident() {
            continue;
        }
        skills.push(SkillAttribution {
            id: id.clone(),
            tokens: estimate_tokens(&skill.body),
            resources: skill.resources.len(),
            usage: "not-instrumented",
        });
    }
    skills.sort_by(|left, right| left.id.cmp(&right.id));

    Ok(AttributionReport {
        schema: SCHEMA,
        generated_at,
        window: window.clone(),
        tool_events,
        rules,
        skills,
    })
}

fn round(value: f64, places: u32) -> f64 {
    let factor = 10f64.powi(places as i32);
    (value * factor).round() / factor
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::{Map, json};

    use crate::canon::{Layer, Rule, RuleMeta, Skill, SkillMeta, Source};

    fn source(path: &str) -> Source {
        Source {
            layer: Layer::Project,
            pack: None,
            path: PathBuf::from(path),
        }
    }

    fn rule(id: &str, paths: Vec<String>, body: &str) -> Rule {
        Rule {
            meta: RuleMeta {
                id: id.to_owned(),
                description: String::new(),
                paths,
            },
            body: body.to_owned(),
            source: source(&format!(".base/canon/rules/{id}.md")),
        }
    }

    fn canon() -> Canon {
        let mut rules = BTreeMap::new();
        rules.insert(
            "always".to_owned(),
            rule("always", Vec::new(), &"x".repeat(400)),
        );
        rules.insert(
            "scoped".to_owned(),
            rule("scoped", vec!["src/**".to_owned()], &"y".repeat(40)),
        );
        let mut skills = BTreeMap::new();
        skills.insert(
            "pickup".to_owned(),
            Skill {
                meta: SkillMeta {
                    id: "pickup".to_owned(),
                    description: String::new(),
                },
                body: "z".repeat(80),
                resources: BTreeMap::from([("ref.md".to_owned(), Vec::new())]),
                source: source(".base/canon/skills/pickup/SKILL.md"),
            },
        );
        Canon {
            rules,
            agents: BTreeMap::new(),
            skills,
            stages: BTreeMap::new(),
            pipelines: BTreeMap::new(),
            policies: BTreeMap::new(),
            verifiers: BTreeMap::new(),
            knowledge: BTreeMap::new(),
            overrides: Vec::new(),
        }
    }

    fn tool(decision: &str, rule: Option<&str>) -> Event {
        let mut attrs = match json!({"tool":"Bash","capability":"shell.exec","decision":decision}) {
            serde_json::Value::Object(map) => map,
            _ => Map::new(),
        };
        if let Some(rule) = rule {
            attrs.insert(
                "rule_id".to_owned(),
                serde_json::Value::String(rule.to_owned()),
            );
        }
        Event {
            schema: super::super::event::SCHEMA.to_owned(),
            id: String::new(),
            ts: "2026-12-02T10:00:00Z".to_owned(),
            kind: "session.tool".to_owned(),
            session: None,
            run: None,
            work_item: None,
            harness: None,
            target: None,
            truncated: None,
            attrs,
        }
    }

    fn window() -> Window {
        Window {
            from: "2026-11-01".to_owned(),
            to: "2026-12-31".to_owned(),
        }
    }

    #[test]
    fn attribution_computes_cost_per_deny_and_scope() {
        let events = vec![
            tool("deny", Some("always")),
            tool("deny", Some("always")),
            tool("allow", None),
            tool("allow", None),
        ];
        let report = compute(&canon(), &events, &window(), None, "now".to_owned()).unwrap();
        assert_eq!(report.tool_events, 4);
        let always = report.rules.iter().find(|r| r.id == "always").unwrap();
        assert_eq!(always.scope, "always-on");
        assert_eq!(always.tokens, 100);
        assert_eq!(always.denials, 2);
        assert_eq!(always.deny_per_100_tool_events, Some(50.0));
        assert_eq!(always.tokens_per_deny, Some(50.0));
        let scoped = report.rules.iter().find(|r| r.id == "scoped").unwrap();
        assert_eq!(scoped.scope, "path-scoped");
        assert_eq!(scoped.tokens_per_deny, None);
        assert!(!scoped.fired);
        assert_eq!(report.skills[0].usage, "not-instrumented");
        assert_eq!(report.skills[0].resources, 1);
    }

    #[test]
    fn filter_selects_one_rule_and_rejects_unknown() {
        let report = compute(&canon(), &[], &window(), Some("scoped"), "now".to_owned()).unwrap();
        assert_eq!(report.rules.len(), 1);
        assert_eq!(report.rules[0].id, "scoped");
        assert!(compute(&canon(), &[], &window(), Some("missing"), "now".to_owned()).is_err());
    }
}
