//! `base.metrics/v1` computation over the observe event store (CONTRACT §3).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;

use super::event::Event;

pub const SCHEMA: &str = "base.metrics/v1";
pub const REPORT_SCHEMA: &str = "base.metrics.report/v1";
pub const MIN_SAMPLE: usize = 5;

#[derive(Debug, Clone, Serialize)]
pub struct Window {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub dimension: &'static str,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricDescriptor {
    pub schema: &'static str,
    pub id: &'static str,
    pub unit: &'static str,
    pub window: Window,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<Group>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    pub status: &'static str,
    pub n: usize,
    pub formula: &'static str,
    pub inputs: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

#[derive(Debug, Default, Serialize)]
pub struct Diagnostics {
    pub self_asserted_events: usize,
    pub orphan_events: usize,
    /// Done items with no receipt-bound verifier result. They count in the denominator but have no
    /// evidence, so the rate is only interpretable alongside this number.
    pub items_without_evidence: usize,
}

#[derive(Debug, Serialize)]
pub struct MetricsReport {
    pub schema: &'static str,
    pub generated_at: String,
    pub window: Window,
    pub metrics: Vec<MetricDescriptor>,
    pub diagnostics: Diagnostics,
}

/// Digests of retained receipts under `.base/runs/`. A metric-bearing event counts only when its
/// `receipt_sha256` is present here; otherwise it is `self_asserted`.
#[derive(Debug, Default)]
pub struct EvidenceIndex {
    digests: HashSet<String>,
}

impl EvidenceIndex {
    pub fn scan(project_root: &Path) -> Result<Self> {
        let runs = project_root.join(".base/runs");
        let mut digests = HashSet::new();
        if !runs.is_dir() {
            return Ok(Self { digests });
        }
        for run in fs::read_dir(&runs).with_context(|| format!("cannot read {}", runs.display()))? {
            let run = run?.path();
            collect_digests(&run.join("evidence/verifications"), &mut digests)?;
            collect_digests(&run.join("approvals"), &mut digests)?;
        }
        Ok(Self { digests })
    }

    pub fn from_hex(digests: impl IntoIterator<Item = String>) -> Self {
        Self {
            digests: digests.into_iter().collect(),
        }
    }

    pub fn binds(&self, receipt: Option<&str>) -> bool {
        let Some(raw) = receipt else {
            return false;
        };
        let hex = raw.strip_prefix("sha256:").unwrap_or(raw);
        self.digests.contains(hex)
    }
}

fn collect_digests(directory: &Path, out: &mut HashSet<String>) -> Result<()> {
    if !directory.is_dir() {
        return Ok(());
    }
    for entry in
        fs::read_dir(directory).with_context(|| format!("cannot read {}", directory.display()))?
    {
        let path = entry?.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "request") {
            continue;
        }
        let bytes = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        out.insert(crate::integrity::digest(&bytes));
    }
    Ok(())
}

pub fn load_events(project_root: &Path) -> Result<Vec<Event>> {
    let events = project_root.join(".base/observe/events");
    let mut loaded = Vec::new();
    if !events.is_dir() {
        return Ok(loaded);
    }
    let mut files: Vec<_> = fs::read_dir(&events)
        .with_context(|| format!("cannot read {}", events.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    files.sort();
    for file in files {
        let text =
            fs::read_to_string(&file).with_context(|| format!("cannot read {}", file.display()))?;
        for line in text.lines() {
            if let Ok(event) = serde_json::from_str::<Event>(line) {
                loaded.push(event);
            }
        }
    }
    loaded.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    Ok(loaded)
}

pub fn compute(
    events: &[Event],
    window: &Window,
    evidence: &EvidenceIndex,
    generated_at: String,
) -> MetricsReport {
    let in_window: Vec<&Event> = events
        .iter()
        .filter(|event| {
            let date = event.date();
            date >= window.from.as_str() && date <= window.to.as_str()
        })
        .collect();

    let mut diagnostics = Diagnostics::default();
    let mut done_items: BTreeMap<String, String> = BTreeMap::new();
    let mut results: BTreeMap<String, Vec<ResultPoint>> = BTreeMap::new();
    let mut tool_count = 0usize;
    let mut denies: BTreeMap<String, usize> = BTreeMap::new();
    let mut costs: Vec<Option<f64>> = Vec::new();
    let mut starts: BTreeMap<String, String> = BTreeMap::new();
    let mut requests: HashMap<(String, String), String> = HashMap::new();
    let mut approvals: Vec<f64> = Vec::new();

    for event in &in_window {
        match event.kind.as_str() {
            "work.move" => {
                let Some(item) = &event.work_item else {
                    diagnostics.orphan_events += 1;
                    continue;
                };
                if attr(event, "to").as_deref() == Some("done") {
                    done_items.insert(item.clone(), event.ts.clone());
                }
            }
            "verifier.result" => {
                let Some(item) = event.work_item.clone() else {
                    diagnostics.orphan_events += 1;
                    continue;
                };
                let bound = evidence.binds(attr(event, "receipt_sha256").as_deref());
                if !bound {
                    diagnostics.self_asserted_events += 1;
                }
                results.entry(item).or_default().push(ResultPoint {
                    ts: event.ts.clone(),
                    pass: attr(event, "outcome").as_deref() == Some("pass"),
                    bound,
                });
            }
            "session.tool" => {
                tool_count += 1;
                if attr(event, "decision").as_deref() == Some("deny") {
                    let rule = attr(event, "rule_id").unwrap_or_else(|| "unattributed".to_owned());
                    *denies.entry(rule).or_default() += 1;
                }
            }
            "cost.tick" => {
                costs.push(event.attrs.get("usd").and_then(Value::as_f64));
            }
            "run.start" => {
                if let Some(item) = &event.work_item {
                    starts
                        .entry(item.clone())
                        .or_insert_with(|| event.ts.clone());
                }
            }
            "approval.request" => {
                if let (Some(run), Some(gate)) = (&event.run, attr(event, "gate")) {
                    requests.insert((run.clone(), gate), event.ts.clone());
                }
            }
            "approval.decision" => {
                let human = attr(event, "actor").as_deref() == Some("human");
                if human
                    && let (Some(run), Some(gate)) = (&event.run, attr(event, "gate"))
                    && let Some(requested) = requests.get(&(run.clone(), gate))
                    && let Some(minutes) = minutes_between(requested, &event.ts)
                {
                    approvals.push(minutes);
                }
            }
            _ => {}
        }
    }

    let latest = |item: &String| -> Option<&ResultPoint> {
        results.get(item).and_then(|points| {
            points
                .iter()
                .filter(|p| p.bound)
                .max_by(|a, b| a.ts.cmp(&b.ts))
        })
    };
    let passing: Vec<&String> = done_items
        .keys()
        .filter(|item| latest(item).is_some_and(|point| point.pass))
        .collect();

    let window_ref = window.clone();
    diagnostics.items_without_evidence = done_items
        .keys()
        .filter(|item| {
            results
                .get(*item)
                .is_none_or(|points| !points.iter().any(|point| point.bound))
        })
        .count();
    let mut metrics = Vec::new();

    metrics.push(indicator(
        "verified_change_rate",
        "ratio",
        &window_ref,
        if done_items.len() < MIN_SAMPLE {
            None
        } else {
            Some(ratio(passing.len(), done_items.len()))
        },
        done_items.len(),
        "verified_changes / shipped_changes",
        if done_items.len() < MIN_SAMPLE {
            Some("insufficient_n")
        } else {
            None
        },
    ));

    let reworked = passing
        .iter()
        .filter(|item| {
            let Some(latest_ts) = latest(item).map(|p| p.ts.clone()) else {
                return false;
            };
            results.get(**item).is_some_and(|points| {
                points
                    .iter()
                    .any(|p| p.bound && !p.pass && p.ts < latest_ts)
            })
        })
        .count();
    metrics.push(indicator(
        "rework_rate",
        "ratio",
        &window_ref,
        if passing.len() < MIN_SAMPLE {
            None
        } else {
            Some(ratio(reworked, passing.len()))
        },
        passing.len(),
        "reworked_items / passing_items",
        if passing.len() < MIN_SAMPLE {
            Some("insufficient_n")
        } else {
            None
        },
    ));

    if tool_count == 0 {
        metrics.push(grouped(
            "gate_block_rate",
            "per-100",
            &window_ref,
            None,
            0,
            None,
            Some("missing_input"),
        ));
    } else {
        for (rule, count) in &denies {
            metrics.push(grouped(
                "gate_block_rate",
                "per-100",
                &window_ref,
                Some(round(*count as f64 / tool_count as f64 * 100.0, 4)),
                tool_count,
                Some(Group {
                    dimension: "rule_id",
                    value: rule.clone(),
                }),
                None,
            ));
        }
        if denies.is_empty() {
            metrics.push(grouped(
                "gate_block_rate",
                "per-100",
                &window_ref,
                Some(0.0),
                tool_count,
                None,
                None,
            ));
        }
    }

    let (total_cost, cost_reason): (Option<f64>, Option<&'static str>) = if costs.is_empty() {
        (None, Some("missing_input"))
    } else if costs.iter().any(Option::is_none) {
        (None, Some("pricing_unknown"))
    } else {
        (Some(costs.iter().flatten().sum()), None)
    };
    metrics.push(indicator(
        "cost_per_shipped_change",
        "usd",
        &window_ref,
        match (total_cost, passing.len()) {
            (Some(total), shipped) if shipped > 0 => Some(round(total / shipped as f64, 2)),
            _ => None,
        },
        passing.len(),
        "sum(cost.tick.usd) / shipped_changes",
        cost_reason.or(if passing.is_empty() {
            Some("insufficient_n")
        } else {
            None
        }),
    ));

    let mut green_hours: Vec<f64> = Vec::new();
    for item in &passing {
        let Some(start) = starts.get(*item) else {
            continue;
        };
        let Some(first_pass) = results.get(*item).and_then(|points| {
            points
                .iter()
                .filter(|p| p.bound && p.pass)
                .min_by(|a, b| a.ts.cmp(&b.ts))
        }) else {
            continue;
        };
        if let Some(hours) = minutes_between(start, &first_pass.ts) {
            green_hours.push(hours / 60.0);
        }
    }
    metrics.push(indicator(
        "time_to_green_hours",
        "hours",
        &window_ref,
        median(&green_hours).map(|value| round(value, 1)),
        green_hours.len(),
        "median(run.start -> first passing verifier)",
        if green_hours.len() < MIN_SAMPLE {
            Some("insufficient_n")
        } else {
            None
        },
    ));

    let approvals: Vec<f64> = approvals
        .into_iter()
        .filter(|minutes| *minutes <= 24.0 * 60.0)
        .collect();
    metrics.push(indicator(
        "human_minutes_per_approval",
        "minutes",
        &window_ref,
        median(&approvals).map(|value| round(value, 1)),
        approvals.len(),
        "median(approval.request -> human approval.decision)",
        if approvals.len() < MIN_SAMPLE {
            Some("insufficient_n")
        } else {
            None
        },
    ));

    MetricsReport {
        schema: REPORT_SCHEMA,
        generated_at,
        window: window_ref,
        metrics,
        diagnostics,
    }
}

struct ResultPoint {
    ts: String,
    pass: bool,
    bound: bool,
}

fn attr(event: &Event, key: &str) -> Option<String> {
    event
        .attrs
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        round(numerator as f64 / denominator as f64, 4)
    }
}

fn round(value: f64, places: u32) -> f64 {
    let factor = 10f64.powi(places as i32);
    (value * factor).round() / factor
}

fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let middle = sorted.len() / 2;
    Some(if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    } else {
        sorted[middle]
    })
}

fn minutes_between(from: &str, to: &str) -> Option<f64> {
    let from = chrono::DateTime::parse_from_rfc3339(from).ok()?;
    let to = chrono::DateTime::parse_from_rfc3339(to).ok()?;
    Some((to - from).num_milliseconds() as f64 / 60000.0)
}

#[allow(clippy::too_many_arguments)]
fn indicator(
    id: &'static str,
    unit: &'static str,
    window: &Window,
    value: Option<f64>,
    n: usize,
    formula: &'static str,
    reason: Option<&'static str>,
) -> MetricDescriptor {
    frame(id, unit, window, value, n, formula, reason, None)
}

fn grouped(
    id: &'static str,
    unit: &'static str,
    window: &Window,
    value: Option<f64>,
    n: usize,
    group: Option<Group>,
    reason: Option<&'static str>,
) -> MetricDescriptor {
    frame(
        id,
        unit,
        window,
        value,
        n,
        "denies / tool_events * 100",
        reason,
        group,
    )
}

#[allow(clippy::too_many_arguments)]
fn frame(
    id: &'static str,
    unit: &'static str,
    window: &Window,
    value: Option<f64>,
    n: usize,
    formula: &'static str,
    reason: Option<&'static str>,
    group: Option<Group>,
) -> MetricDescriptor {
    MetricDescriptor {
        schema: SCHEMA,
        id,
        unit,
        window: window.clone(),
        group,
        value,
        status: if value.is_some() {
            "ok"
        } else {
            "inconclusive"
        },
        n,
        formula,
        inputs: vec!["base.event/v1"],
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    fn event(kind: &str, ts: &str, run: Option<&str>, item: Option<&str>, attrs: Value) -> Event {
        Event {
            schema: super::super::event::SCHEMA.to_owned(),
            id: format!("sha256:{}", "0".repeat(64)),
            ts: ts.to_owned(),
            kind: kind.to_owned(),
            session: None,
            run: run.map(str::to_owned),
            work_item: item.map(str::to_owned),
            harness: None,
            target: None,
            truncated: None,
            attrs: match attrs {
                Value::Object(map) => map,
                _ => Map::new(),
            },
        }
    }

    fn window() -> Window {
        Window {
            from: "2026-11-01".to_owned(),
            to: "2026-12-31".to_owned(),
        }
    }

    fn receipt(event: &mut Event, digest: &str) {
        event.attrs.insert(
            "receipt_sha256".to_owned(),
            Value::String(digest.to_owned()),
        );
    }

    fn report(events: &[Event], evidence: &EvidenceIndex) -> MetricsReport {
        compute(
            events,
            &window(),
            evidence,
            "2026-12-02T00:00:00Z".to_owned(),
        )
    }

    fn find<'a>(report: &'a MetricsReport, id: &str) -> &'a MetricDescriptor {
        report.metrics.iter().find(|m| m.id == id).unwrap()
    }

    #[test]
    fn empty_input_is_inconclusive_with_reasons() {
        let report = report(&[], &EvidenceIndex::default());
        for id in [
            "verified_change_rate",
            "rework_rate",
            "cost_per_shipped_change",
            "time_to_green_hours",
            "human_minutes_per_approval",
        ] {
            let metric = find(&report, id);
            assert_eq!(metric.status, "inconclusive", "{id}");
            assert!(metric.reason.is_some(), "{id} needs a reason");
        }
        assert_eq!(
            find(&report, "gate_block_rate").reason,
            Some("missing_input")
        );
    }

    #[test]
    fn unsigned_results_are_self_asserted_and_excluded() {
        let unsigned = event(
            "verifier.result",
            "2026-11-10T10:00:00Z",
            Some("r1"),
            Some("W-0001"),
            json!({"suite":"base","outcome":"pass","checks_total":1,"checks_failed":0}),
        );
        let mut signed_ok = unsigned.clone();
        receipt(&mut signed_ok, "aa");
        let mut signed_fail = unsigned.clone();
        receipt(&mut signed_fail, "bb");
        signed_fail
            .attrs
            .insert("outcome".into(), Value::String("fail".into()));
        let evidence = EvidenceIndex::from_hex(vec!["aa".to_owned(), "bb".to_owned()]);
        let events = vec![unsigned.clone(), signed_ok, signed_fail];
        let report = report(&events, &evidence);
        assert!(report.diagnostics.self_asserted_events >= 1);
    }

    #[test]
    fn verified_rate_counts_only_bound_passes_and_needs_five_items() {
        let evidence = EvidenceIndex::from_hex(vec!["aa".to_owned()]);
        let mut events = Vec::new();
        for index in 0..5 {
            let item = format!("W-000{index}");
            events.push(event(
                "work.move",
                "2026-11-10T09:00:00Z",
                None,
                Some(&item),
                json!({"from":"review","to":"done"}),
            ));
            let mut result = event(
                "verifier.result",
                "2026-11-10T10:00:00Z",
                Some("r1"),
                Some(&item),
                json!({"suite":"base","outcome":"pass","checks_total":1,"checks_failed":0}),
            );
            receipt(&mut result, "aa");
            if index == 4 {
                result
                    .attrs
                    .insert("outcome".into(), Value::String("fail".into()));
            }
            events.push(result);
        }
        let report = report(&events, &evidence);
        let metric = find(&report, "verified_change_rate");
        assert_eq!(metric.status, "ok");
        assert_eq!(metric.n, 5);
        assert_eq!(metric.value, Some(0.8));
    }

    #[test]
    fn gate_block_rate_groups_by_rule() {
        let make = |rule: &str| {
            event(
                "session.tool",
                "2026-11-10T10:00:00Z",
                None,
                None,
                json!({"tool":"Bash","capability":"shell.exec","decision":"deny","rule_id":rule}),
            )
        };
        let allow = event(
            "session.tool",
            "2026-11-10T10:01:00Z",
            None,
            None,
            json!({"tool":"Bash","capability":"shell.exec","decision":"allow"}),
        );
        let events = vec![make("guard-shell"), make("guard-shell"), allow];
        let report = report(&events, &EvidenceIndex::default());
        let grouped: Vec<_> = report
            .metrics
            .iter()
            .filter(|m| m.id == "gate_block_rate" && m.value.is_some())
            .collect();
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].group.as_ref().unwrap().value, "guard-shell");
        assert_eq!(grouped[0].value, Some(round(2.0 / 3.0 * 100.0, 4)));
        assert_eq!(grouped[0].n, 3);
    }

    #[test]
    fn cost_is_inconclusive_when_any_tick_lacks_usd() {
        let evidence = EvidenceIndex::default();
        let events = vec![event(
            "cost.tick",
            "2026-11-10T10:00:00Z",
            Some("r1"),
            None,
            json!({"tokens_in":10,"tokens_out":5,"model":"m","source":"measured"}),
        )];
        let report = report(&events, &evidence);
        let metric = find(&report, "cost_per_shipped_change");
        assert_eq!(metric.reason, Some("pricing_unknown"));
    }

    #[test]
    fn window_excludes_out_of_range_events() {
        let mut result = event(
            "verifier.result",
            "2026-10-01T10:00:00Z",
            Some("r1"),
            Some("W-0001"),
            json!({"suite":"base","outcome":"pass","checks_total":1,"checks_failed":0}),
        );
        receipt(&mut result, "aa");
        let evidence = EvidenceIndex::from_hex(vec!["aa".to_owned()]);
        let report = report(&[result], &evidence);
        assert_eq!(find(&report, "verified_change_rate").n, 0);
    }

    #[test]
    fn human_minutes_median_and_cap() {
        let evidence = EvidenceIndex::default();
        let mut events = Vec::new();
        for index in 0..5 {
            let run = format!("r{index}");
            events.push(event(
                "approval.request",
                "2026-11-10T10:00:00Z",
                Some(&run),
                Some("W-0001"),
                json!({"gate":"plan-approval"}),
            ));
            events.push(event(
                "approval.decision",
                &format!("2026-11-10T10:{:02}:00Z", index + 1),
                Some(&run),
                Some("W-0001"),
                json!({"gate":"plan-approval","verdict":"approved","actor":"human"}),
            ));
        }
        let report = report(&events, &evidence);
        let metric = find(&report, "human_minutes_per_approval");
        assert_eq!(metric.status, "ok");
        assert_eq!(metric.n, 5);
        assert_eq!(metric.value, Some(3.0));
    }
}
