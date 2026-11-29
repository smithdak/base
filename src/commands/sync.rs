use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::cli::SyncArgs;
use crate::config::{Config, Target};
use crate::integrity::{generated_digest, is_link_or_reparse_point};
use crate::render;

use super::{load_project, print_json};

#[derive(Debug, Serialize)]
pub(super) struct SyncFileDiff {
    pub path: String,
    pub status: &'static str,
    pub binary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unified: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct SyncReport {
    pub mode: &'static str,
    pub written: Vec<String>,
    pub unchanged: Vec<String>,
    pub removed: Vec<String>,
    pub drift: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diffs: Vec<SyncFileDiff>,
}

pub fn run(project_root: &Path, args: SyncArgs, json: bool) -> Result<()> {
    if args.check && args.force {
        bail!("--check and --force cannot be used together");
    }
    if args.diff && args.force {
        bail!("--diff and --force cannot be used together");
    }
    let preview_only = args.check || args.diff;
    let mut report = synchronize_impl(project_root, preview_only, args.force, args.diff)?;
    if args.diff && !args.check {
        report.mode = "diff";
    }

    if args.check && !report.drift.is_empty() {
        if json {
            print_json(&report)?;
        } else if args.diff {
            print_diffs(&report);
        }
        bail!(
            "generated output is out of sync: {}",
            report.drift.join(", ")
        );
    }

    if json {
        print_json(&report)
    } else if args.diff {
        if report.diffs.is_empty() && report.drift.is_empty() {
            println!(
                "no changes ({} generated files up to date)",
                report.unchanged.len()
            );
        } else {
            print_diffs(&report);
            if report.diffs.is_empty() && !report.drift.is_empty() {
                println!(
                    "manifest drift without file content changes: {}",
                    report.drift.join(", ")
                );
            }
        }
        Ok(())
    } else if args.check {
        println!(
            "sync check passed ({} generated files)",
            report.unchanged.len()
        );
        Ok(())
    } else {
        println!(
            "synced {} files ({} written, {} unchanged, {} removed)",
            report.written.len() + report.unchanged.len(),
            report.written.len(),
            report.unchanged.len(),
            report.removed.len()
        );
        Ok(())
    }
}

fn print_diffs(report: &SyncReport) {
    for diff in &report.diffs {
        if let Some(text) = &diff.unified {
            print!("{text}");
        } else {
            println!("{} {} (binary or manifest-only)", diff.status, diff.path);
        }
    }
}

/// Compile canon and apply it to generated surfaces without printing.
/// Write mode stamps the new manifest; check mode only reports drift.
pub(super) fn synchronize(project_root: &Path, check: bool, force: bool) -> Result<SyncReport> {
    synchronize_impl(project_root, check, force, false)
}

fn synchronize_impl(
    project_root: &Path,
    check: bool,
    force: bool,
    include_diff: bool,
) -> Result<SyncReport> {
    let (mut config, canon) = load_project(project_root)?;
    let mut rendered = render::render(&canon, &config)?;
    apply_native_overlays(project_root, &config, &mut rendered)?;
    let new_manifest: BTreeMap<String, String> = rendered
        .iter()
        .map(|(path, content)| (path.clone(), generated_digest(content)))
        .collect();

    let mut report = SyncReport {
        mode: if check { "check" } else { "write" },
        written: Vec::new(),
        unchanged: Vec::new(),
        removed: Vec::new(),
        drift: Vec::new(),
        diffs: Vec::new(),
    };

    if !check {
        preflight(
            project_root,
            &config.generated,
            &rendered,
            &new_manifest,
            force,
        )?;
    }

    for (relative, expected_content) in &rendered {
        let path = output_path(project_root, relative)?;
        let existing = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            Err(err) => {
                return Err(err).with_context(|| format!("cannot read {}", path.display()));
            }
        };
        let old_hash = config.generated.get(relative);
        let expected_hash = new_manifest
            .get(relative)
            .expect("manifest built from output");

        if check {
            match existing {
                None => {
                    report.drift.push(format!("missing {relative}"));
                    if include_diff {
                        let (binary, unified) = unified_diff(relative, b"", expected_content);
                        report.diffs.push(SyncFileDiff {
                            path: relative.clone(),
                            status: "add",
                            binary,
                            unified: (!unified.is_empty()).then_some(unified),
                        });
                    }
                }
                Some(content) if generated_digest(&content) != *expected_hash => {
                    report.drift.push(format!("content differs {relative}"));
                    if include_diff {
                        let (binary, unified) = unified_diff(relative, &content, expected_content);
                        report.diffs.push(SyncFileDiff {
                            path: relative.clone(),
                            status: "modify",
                            binary,
                            unified: (!unified.is_empty()).then_some(unified),
                        });
                    }
                }
                Some(_) if old_hash != Some(expected_hash) => {
                    report
                        .drift
                        .push(format!("manifest hash differs {relative}"));
                }
                Some(_) => report.unchanged.push(relative.clone()),
            }
            continue;
        }

        if let Some(existing) = &existing {
            let existing_hash = generated_digest(existing);
            if existing_hash == *expected_hash {
                report.unchanged.push(relative.clone());
                continue;
            }
            match old_hash {
                Some(recorded) if &existing_hash != recorded && !force => bail!(
                    "generated file {} was hand-modified; use `base sync --force` to replace it",
                    path.display()
                ),
                None if existing_hash != *expected_hash && !force => bail!(
                    "refusing to overwrite unowned file {}; move it or use `base sync --force`",
                    path.display()
                ),
                _ => {}
            }
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let parent = path.parent().unwrap_or(project_root);
        let mut temporary = tempfile::NamedTempFile::new_in(parent).with_context(|| {
            format!(
                "cannot create temporary generated file under {}",
                parent.display()
            )
        })?;
        std::io::Write::write_all(&mut temporary, expected_content)
            .with_context(|| format!("cannot write generated file {}", path.display()))?;
        temporary
            .as_file()
            .sync_all()
            .with_context(|| format!("cannot sync generated file {}", path.display()))?;
        temporary
            .persist(&path)
            .map_err(|error| error.error)
            .with_context(|| {
                format!(
                    "cannot atomically replace generated file {}",
                    path.display()
                )
            })?;
        report.written.push(relative.clone());
    }

    for (relative, old_hash) in &config.generated {
        if rendered.contains_key(relative) {
            continue;
        }
        let path = output_path(project_root, relative)?;
        if check {
            report
                .drift
                .push(format!("stale manifest entry {relative}"));
            if include_diff && path.exists() {
                let existing =
                    fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
                let (binary, unified) = unified_diff(relative, &existing, b"");
                report.diffs.push(SyncFileDiff {
                    path: relative.clone(),
                    status: "remove",
                    binary,
                    unified: (!unified.is_empty()).then_some(unified),
                });
            }
            continue;
        }
        if path.exists() {
            let existing_hash = generated_digest(
                &fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?,
            );
            if &existing_hash != old_hash && !force {
                bail!(
                    "stale generated file {} was hand-modified; use --force to remove it",
                    path.display()
                );
            }
            fs::remove_file(&path)
                .with_context(|| format!("cannot remove stale output {}", path.display()))?;
            remove_empty_parents(path.parent(), project_root)?;
        }
        report.removed.push(relative.clone());
    }

    if !check {
        config.generated = new_manifest;
        config.save(project_root)?;
    }

    Ok(report)
}

pub(super) const NATIVE_OVERLAYS: [(&str, &[Target], bool); 10] = [
    ("CLAUDE.md", &[Target::Claude], false),
    (".claude/settings.json", &[Target::Claude], true),
    (
        "AGENTS.md",
        &[Target::Codex, Target::Gemini, Target::Antigravity],
        false,
    ),
    (".codex/hooks.json", &[Target::Codex], true),
    (".github/copilot-instructions.md", &[Target::Copilot], false),
    (".github/hooks/base.json", &[Target::Copilot], true),
    (".cursor/rules/base.mdc", &[Target::Cursor], false),
    (".cursor/hooks.json", &[Target::Cursor], true),
    (".gemini/settings.json", &[Target::Gemini], true),
    (".agents/hooks.json", &[Target::Antigravity], true),
];

fn apply_native_overlays(
    project_root: &Path,
    config: &Config,
    rendered: &mut render::RenderedFiles,
) -> Result<()> {
    for (relative, targets, json) in NATIVE_OVERLAYS {
        let overlay_relative = format!(".base/native/{relative}");
        let overlay_path = output_path(project_root, &overlay_relative)?;
        if !overlay_path.is_file() {
            continue;
        }
        if !targets.iter().any(|target| config.targets.contains(target)) {
            let expected = targets
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            bail!("native overlay `{overlay_relative}` targets disabled harness `{expected}`");
        }
        let overlay = fs::read(&overlay_path)
            .with_context(|| format!("cannot read native overlay {}", overlay_path.display()))?;
        if json {
            let overlay_value: Value = serde_json::from_slice(&overlay)
                .with_context(|| format!("invalid JSON in native overlay `{overlay_relative}`"))?;
            if !overlay_value.is_object() {
                bail!("native JSON overlay `{overlay_relative}` must contain an object");
            }
            if overlay_value
                .get("disableAllHooks")
                .and_then(Value::as_bool)
                == Some(true)
                || (relative == ".agents/hooks.json"
                    && (overlay_value.get("enabled").and_then(Value::as_bool) == Some(false)
                        || overlay_value.get("disabled").and_then(Value::as_bool) == Some(true)
                        || overlay_value
                            .get("disabled")
                            .and_then(Value::as_array)
                            .is_some_and(|items| {
                                items.iter().filter_map(Value::as_str).any(|s| s == "base")
                            })
                        || overlay_value
                            .get("base")
                            .and_then(|value| value.get("enabled"))
                            .and_then(Value::as_bool)
                            == Some(false)
                        || overlay_value
                            .get("base")
                            .and_then(|value| value.get("disabled"))
                            .and_then(Value::as_bool)
                            == Some(true)))
                || (relative == ".gemini/settings.json"
                    && (overlay_value
                        .get("hooksConfig")
                        .and_then(|value| value.get("enabled"))
                        .and_then(Value::as_bool)
                        == Some(false)
                        || overlay_value
                            .get("hooks")
                            .and_then(|value| value.get("enabled"))
                            .and_then(Value::as_bool)
                            == Some(false)
                        || overlay_value
                            .get("tools")
                            .and_then(|value| value.get("enableHooks"))
                            .and_then(Value::as_bool)
                            == Some(false)
                        || gemini_overlay_disables_base_hooks(&overlay_value)))
            {
                bail!("native JSON overlay `{overlay_relative}` cannot disable Base-owned hooks");
            }
            let mut base_value = match rendered.get(relative) {
                Some(base) => serde_json::from_slice(base)
                    .with_context(|| format!("invalid generated JSON for `{relative}`"))?,
                None => Value::Object(Map::new()),
            };
            merge_json_base_wins(&mut base_value, overlay_value);
            let mut source = serde_json::to_vec_pretty(&base_value).with_context(|| {
                format!("cannot serialize composed native surface `{relative}`")
            })?;
            source.push(b'\n');
            rendered.insert(relative.to_owned(), source);
        } else {
            let base = rendered.get(relative).with_context(|| {
                format!("native Markdown overlay `{overlay_relative}` has no generated target")
            })?;
            let base = std::str::from_utf8(base)
                .with_context(|| format!("generated Markdown `{relative}` is not UTF-8"))?;
            let overlay = std::str::from_utf8(&overlay).with_context(|| {
                format!("native Markdown overlay `{overlay_relative}` is not UTF-8")
            })?;
            let composed = format!(
                "{}\n<!-- project native supplement from {} -->\n\n{}\n",
                base.trim_end(),
                overlay_relative,
                overlay.trim()
            );
            rendered.insert(relative.to_owned(), composed.into_bytes());
        }
    }
    Ok(())
}

fn merge_json_base_wins(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(base), Value::Object(overlay)) => {
            for (key, overlay_value) in overlay {
                match base.get_mut(&key) {
                    Some(base_value) => merge_json_base_wins(base_value, overlay_value),
                    None => {
                        base.insert(key, overlay_value);
                    }
                }
            }
        }
        (Value::Array(base), Value::Array(overlay)) => {
            let mut merged = Vec::with_capacity(overlay.len() + base.len());
            for item in overlay {
                if !merged.contains(&item) && !base.contains(&item) {
                    merged.push(item);
                }
            }
            for item in base.drain(..) {
                if !merged.contains(&item) {
                    merged.push(item);
                }
            }
            *base = merged;
        }
        // Canonical Base values win scalar/type conflicts so a native overlay
        // cannot remove required hook or policy fields.
        _ => {}
    }
}

fn gemini_overlay_disables_base_hooks(overlay_value: &Value) -> bool {
    [
        overlay_value.pointer("/hooksConfig/disabled"),
        overlay_value.pointer("/hooks/disabled"),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_array)
    .flatten()
    .filter_map(Value::as_str)
    .any(|entry| {
        entry == "base"
            || entry == "base-gates"
            || entry.starts_with("base-policy-")
            || entry.trim_start().starts_with("base __hook ")
    })
}

fn preflight(
    project_root: &Path,
    old_manifest: &BTreeMap<String, String>,
    rendered: &render::RenderedFiles,
    new_manifest: &BTreeMap<String, String>,
    force: bool,
) -> Result<()> {
    for (relative, expected_hash) in new_manifest {
        let path = output_path(project_root, relative)?;
        if !path.exists() {
            continue;
        }
        let existing_hash = generated_digest(
            &fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?,
        );
        match old_manifest.get(relative) {
            Some(recorded)
                if &existing_hash != recorded && &existing_hash != expected_hash && !force =>
            {
                bail!(
                    "generated file {} was hand-modified; use `base sync --force` to replace it",
                    path.display()
                );
            }
            None if &existing_hash != expected_hash && !force => bail!(
                "refusing to overwrite unowned file {}; move it or use `base sync --force`",
                path.display()
            ),
            _ => {}
        }
    }
    for (relative, recorded) in old_manifest {
        if rendered.contains_key(relative) {
            continue;
        }
        let path = output_path(project_root, relative)?;
        if path.exists() && generated_digest(&fs::read(&path)?) != *recorded && !force {
            bail!(
                "stale generated file {} was hand-modified; use --force to remove it",
                path.display()
            );
        }
    }
    Ok(())
}

fn output_path(project_root: &Path, relative: &str) -> Result<PathBuf> {
    let relative_path = Path::new(relative);
    if relative_path.is_absolute() {
        bail!("unsafe generated output path `{relative}`");
    }
    let mut output = project_root.to_path_buf();
    for component in relative_path.components() {
        let std::path::Component::Normal(component) = component else {
            bail!("unsafe generated output path `{relative}`");
        };
        output.push(component);
        match fs::symlink_metadata(&output) {
            Ok(metadata) if is_link_or_reparse_point(&metadata) => bail!(
                "generated output path `{relative}` traverses link or reparse point {}",
                output.display()
            ),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("cannot inspect generated output path {}", output.display())
                });
            }
        }
    }
    Ok(output)
}

fn remove_empty_parents(mut directory: Option<&Path>, project_root: &Path) -> Result<()> {
    while let Some(path) = directory {
        if path == project_root || !path.starts_with(project_root) {
            break;
        }
        match fs::remove_dir(path) {
            Ok(()) => directory = path.parent(),
            Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                directory = path.parent();
            }
            Err(error) => {
                return Err(error).with_context(|| format!("cannot remove {}", path.display()));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn split_normalized_lines(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n");
    normalized.lines().map(str::to_owned).collect()
}

fn unified_diff(path: &str, old_bytes: &[u8], new_bytes: &[u8]) -> (bool, String) {
    let (Ok(old_str), Ok(new_str)) = (
        std::str::from_utf8(old_bytes),
        std::str::from_utf8(new_bytes),
    ) else {
        return (
            true,
            format!(
                "--- a/{path}\n+++ b/{path}\nBinary files differ ({} -> {} bytes)\n",
                old_bytes.len(),
                new_bytes.len()
            ),
        );
    };

    let old_lines = split_normalized_lines(old_str);
    let new_lines = split_normalized_lines(new_str);
    if old_lines == new_lines {
        let old_norm = old_str.replace("\r\n", "\n");
        let new_norm = new_str.replace("\r\n", "\n");
        if old_norm == new_norm {
            return (false, String::new());
        }
        let mut out = String::new();
        let _ = writeln!(out, "--- a/{path}");
        let _ = writeln!(out, "+++ b/{path}");
        if let Some(last) = old_lines.last() {
            let line_no = old_lines.len();
            let _ = writeln!(out, "@@ -{line_no},1 +{line_no},1 @@");
            let _ = writeln!(out, "-{last}");
            if !old_norm.ends_with('\n') {
                let _ = writeln!(out, "\\ No newline at end of file");
            }
            let _ = writeln!(out, "+{last}");
            if !new_norm.ends_with('\n') {
                let _ = writeln!(out, "\\ No newline at end of file");
            }
        } else {
            let _ = writeln!(out, "@@ -0,0 +1,1 @@");
            if !old_norm.ends_with('\n') {
                let _ = writeln!(out, "\\ No newline at end of file");
            }
            let _ = writeln!(out, "+");
            if !new_norm.ends_with('\n') {
                let _ = writeln!(out, "\\ No newline at end of file");
            }
        }
        return (false, out);
    }

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix + prefix < old_lines.len()
        && suffix + prefix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid = &old_lines[prefix..old_lines.len() - suffix];
    let new_mid = &new_lines[prefix..new_lines.len() - suffix];

    let mut ops: Vec<DiffOp<'_>> = Vec::with_capacity(old_lines.len() + new_mid.len());
    for line in &old_lines[..prefix] {
        ops.push(DiffOp::Equal(line));
    }

    let cells = (old_mid.len() + 1).saturating_mul(new_mid.len() + 1);
    if !old_mid.is_empty() && !new_mid.is_empty() && cells <= 2_000_000 {
        let m = old_mid.len();
        let n = new_mid.len();
        let mut dp = vec![0_u32; (m + 1) * (n + 1)];
        let stride = n + 1;
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * stride + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                ops.push(DiffOp::Equal(&old_mid[i]));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(DiffOp::Delete(&old_mid[i]));
                i += 1;
            } else {
                ops.push(DiffOp::Insert(&new_mid[j]));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Delete(&old_mid[i]));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Insert(&new_mid[j]));
            j += 1;
        }
    } else {
        for line in old_mid {
            ops.push(DiffOp::Delete(line));
        }
        for line in new_mid {
            ops.push(DiffOp::Insert(line));
        }
    }

    for line in &old_lines[old_lines.len() - suffix..] {
        ops.push(DiffOp::Equal(line));
    }

    const CONTEXT: usize = 3;
    let change_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(idx, op)| (!matches!(op, DiffOp::Equal(_))).then_some(idx))
        .collect();
    if change_indices.is_empty() {
        return (false, String::new());
    }

    let mut out = String::new();
    let _ = writeln!(out, "--- a/{path}");
    let _ = writeln!(out, "+++ b/{path}");

    let mut hunks: Vec<(usize, usize)> = Vec::new();
    let mut start = change_indices[0].saturating_sub(CONTEXT);
    let mut end = (change_indices[0] + CONTEXT + 1).min(ops.len());
    for idx in change_indices.into_iter().skip(1) {
        let next_start = idx.saturating_sub(CONTEXT);
        let next_end = (idx + CONTEXT + 1).min(ops.len());
        if next_start <= end {
            end = next_end;
        } else {
            hunks.push((start, end));
            start = next_start;
            end = next_end;
        }
    }
    hunks.push((start, end));

    for (h_start, h_end) in hunks {
        let mut old_before = 0usize;
        let mut new_before = 0usize;
        for op in &ops[..h_start] {
            match op {
                DiffOp::Equal(_) => {
                    old_before += 1;
                    new_before += 1;
                }
                DiffOp::Delete(_) => old_before += 1,
                DiffOp::Insert(_) => new_before += 1,
            }
        }
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        for op in &ops[h_start..h_end] {
            match op {
                DiffOp::Equal(_) => {
                    old_count += 1;
                    new_count += 1;
                }
                DiffOp::Delete(_) => old_count += 1,
                DiffOp::Insert(_) => new_count += 1,
            }
        }
        let old_hdr_start = if old_count == 0 {
            old_before
        } else {
            old_before + 1
        };
        let new_hdr_start = if new_count == 0 {
            new_before
        } else {
            new_before + 1
        };
        let _ = writeln!(
            out,
            "@@ -{old_hdr_start},{old_count} +{new_hdr_start},{new_count} @@"
        );
        for op in &ops[h_start..h_end] {
            match op {
                DiffOp::Equal(line) => {
                    let _ = writeln!(out, " {line}");
                }
                DiffOp::Delete(line) => {
                    let _ = writeln!(out, "-{line}");
                }
                DiffOp::Insert(line) => {
                    let _ = writeln!(out, "+{line}");
                }
            }
        }
    }

    (false, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrity::digest;

    #[test]
    fn sha256_is_stable() {
        assert_eq!(
            digest(b"base"),
            "cae662172fd450bb0cd710a769079c05bfc5d8e35efa6576edc7d0377afdd4a2"
        );
    }

    #[test]
    fn generated_text_hashes_are_crlf_insensitive_but_binary_hashes_are_exact() {
        assert_eq!(
            generated_digest(b"one\ntwo\n"),
            generated_digest(b"one\r\ntwo\r\n")
        );
        assert_ne!(
            generated_digest(b"one\ntwo\n"),
            generated_digest(b"one\r\ntoo\r\n")
        );
        assert_ne!(
            generated_digest(&[0xff, b'\n']),
            generated_digest(&[0xff, b'\r', b'\n'])
        );
    }

    #[test]
    fn unified_diff_handles_text_crlf_and_binary_inputs() {
        let (bin, empty_eq) = unified_diff("CLAUDE.md", b"a\r\nb\r\n", b"a\nb\n");
        assert!(!bin);
        assert!(empty_eq.is_empty());

        let (bin, mod_diff) = unified_diff(
            "CLAUDE.md",
            b"line1\nline2\nline3\n",
            b"line1\nchanged\nline3\n",
        );
        assert!(!bin);
        assert!(mod_diff.contains("--- a/CLAUDE.md"));
        assert!(mod_diff.contains("-line2"));
        assert!(mod_diff.contains("+changed"));

        let (bin, add_diff) = unified_diff("NEW.md", b"", b"hello\n");
        assert!(!bin);
        assert!(add_diff.contains("@@ -0,0 +1,1 @@"));
        assert!(add_diff.contains("+hello"));

        let (bin, bin_diff) = unified_diff("bin.dat", &[0xff, 0x00], &[0xff, 0x01, 0x02]);
        assert!(bin);
        assert!(bin_diff.contains("Binary files differ (2 -> 3 bytes)"));

        let (bin, nl_diff) = unified_diff("CLAUDE.md", b"hello\n", b"hello");
        assert!(!bin);
        assert!(nl_diff.contains("\\ No newline at end of file"));

        let (bin, empty_nl_diff) = unified_diff("CLAUDE.md", b"", b"\n");
        assert!(!bin);
        assert!(empty_nl_diff.contains("@@ -0,0 +1,1 @@"));
    }

    #[cfg(unix)]
    #[test]
    fn output_paths_refuse_symlink_components() {
        use std::os::unix::fs::symlink;

        let project = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        symlink(outside.path(), project.path().join(".claude")).unwrap();
        let error = output_path(project.path(), ".claude/settings.json").unwrap_err();
        assert!(error.to_string().contains("traverses link"));
        assert!(!outside.path().join("settings.json").exists());
    }
}
