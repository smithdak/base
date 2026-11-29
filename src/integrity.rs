use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

#[cfg(windows)]
pub(crate) fn is_link_or_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub(crate) fn is_link_or_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

pub(crate) fn read_regular_no_link(path: &Path) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("cannot stat {}", path.display())),
    };
    if is_link_or_reparse_point(&meta) || !meta.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Some(bytes))
}

pub(crate) enum RelativePathState {
    Missing,
    RegularFile,
    RegularDir,
    LinkOrReparse(String),
    Other,
}

pub(crate) fn probe_relative_path(root: &Path, relative: &str) -> Result<RelativePathState> {
    if validate_relative_path(relative, "relative path").is_err() {
        return Ok(RelativePathState::Other);
    }
    let mut current = root.to_path_buf();
    let mut traversed = Vec::new();
    let components: Vec<&str> = relative.split('/').collect();
    for (idx, component) in components.iter().enumerate() {
        current.push(component);
        traversed.push(*component);
        let meta = match fs::symlink_metadata(&current) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(RelativePathState::Missing);
            }
            Err(err) => {
                return Err(err).with_context(|| format!("cannot stat {}", current.display()));
            }
        };
        if is_link_or_reparse_point(&meta) {
            return Ok(RelativePathState::LinkOrReparse(traversed.join("/")));
        }
        if idx + 1 == components.len() {
            return Ok(if meta.is_file() {
                RelativePathState::RegularFile
            } else if meta.is_dir() {
                RelativePathState::RegularDir
            } else {
                RelativePathState::Other
            });
        }
        if !meta.is_dir() {
            return Ok(RelativePathState::Other);
        }
    }
    Ok(RelativePathState::Missing)
}

pub(crate) fn read_safe_relative_file(root: &Path, relative: &str) -> Result<Option<Vec<u8>>> {
    if !matches!(
        probe_relative_path(root, relative)?,
        RelativePathState::RegularFile
    ) {
        return Ok(None);
    }
    let current = relative
        .split('/')
        .fold(root.to_path_buf(), |acc, part| acc.join(part));
    let bytes = fs::read(&current).with_context(|| format!("cannot read {}", current.display()))?;
    Ok(Some(bytes))
}

pub(crate) fn read_to_string_no_link(path: &Path) -> Result<String> {
    let meta =
        fs::symlink_metadata(path).with_context(|| format!("cannot stat {}", path.display()))?;
    if is_link_or_reparse_point(&meta) {
        bail!(
            "refusing to follow symlink or reparse point {}",
            path.display()
        );
    }
    fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

pub fn digest(content: &[u8]) -> String {
    let bytes = Sha256::digest(content);
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut output, "{byte:02x}").expect("write to string");
    }
    output
}

pub(crate) fn generated_digest(content: &[u8]) -> String {
    let Ok(text) = std::str::from_utf8(content) else {
        return digest(content);
    };
    if !text.contains("\r\n") {
        return digest(content);
    }
    digest(text.replace("\r\n", "\n").as_bytes())
}

pub fn validate_relative_path(value: &str, kind: &str) -> Result<()> {
    let path = Path::new(value);
    if value.trim().is_empty()
        || value != value.trim()
        || path.has_root()
        || value.contains(':')
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || value.split('/').any(|component| {
            component.is_empty()
                || matches!(component, "." | "..")
                || !portable_component(component)
        })
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        bail!("{kind} must be a clean relative path, got `{value}`");
    }
    Ok(())
}

pub fn portable_component(component: &str) -> bool {
    if component.is_empty()
        || component.ends_with(['.', ' '])
        || component
            .chars()
            .any(|character| character.is_control() || "<>\"|?*:".contains(character))
    {
        return false;
    }
    let stem = component
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

pub fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Linear-time, ReDoS-free wildcard match (`*` = zero or more chars, `?` = one char).
fn wildcard_match(pattern: &str, text: &str, case_insensitive: bool) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < txt.len() {
        if pi < pat.len()
            && (pat[pi] == '?'
                || (if case_insensitive {
                    pat[pi].eq_ignore_ascii_case(&txt[ti])
                } else {
                    pat[pi] == txt[ti]
                }))
        {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            star_ti += 1;
            ti = star_ti;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Match a canonical tool-name glob (`*`, `?`, case-insensitive).
pub fn tool_glob_match(pattern: &str, candidate: &str) -> bool {
    wildcard_match(pattern, candidate, true)
}

/// Linear-time path-segment glob matcher (`*` within a segment, `**` across 0+ segments, `?` one non-`/` char).
pub fn glob_match(pattern: &str, candidate: &str) -> bool {
    let normalize_segments = |raw: &str, trim_win_dots: bool| -> Vec<String> {
        let unified = raw.trim().replace('\\', "/");
        unified
            .split('/')
            .filter_map(|part| {
                if part.is_empty() || part == "." {
                    return None;
                }
                let cleaned = if trim_win_dots && cfg!(windows) && part != ".." {
                    part.trim_end_matches(['.', ' '])
                } else {
                    part
                };
                if cleaned.is_empty() {
                    None
                } else {
                    Some(cleaned.to_owned())
                }
            })
            .collect()
    };
    let pat = normalize_segments(pattern, false);
    let cand = normalize_segments(candidate, true);
    let case_insensitive = cfg!(any(windows, target_os = "macos"));

    let (mut pi, mut ci) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ci: usize = 0;

    while ci < cand.len() {
        if pi < pat.len() && pat[pi] == "**" {
            star_pi = Some(pi);
            star_ci = ci;
            pi += 1;
        } else if pi < pat.len() && wildcard_match(&pat[pi], &cand[ci], case_insensitive) {
            pi += 1;
            ci += 1;
        } else if let Some(sp) = star_pi {
            star_ci += 1;
            ci = star_ci;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == "**" {
        pi += 1;
    }
    pi == pat.len()
}

fn strip_extended_prefix(path: &str) -> String {
    if path.len() >= 8 && path[..8].eq_ignore_ascii_case("//?/UNC/") {
        return format!("//{}", &path[8..]);
    }
    path.strip_prefix("//?/")
        .or_else(|| path.strip_prefix("//./"))
        .unwrap_or(path)
        .to_owned()
}

fn is_abs_slash_path(path: &str) -> bool {
    path.starts_with('/') || path.as_bytes().get(1).is_some_and(|byte| *byte == b':')
}

fn lexical_clean_abs(path: &str) -> String {
    let cleaned = strip_extended_prefix(path);
    let (prefix, rest) = if let Some(unc) = cleaned.strip_prefix("//") {
        let mut parts = unc.splitn(3, '/');
        match (parts.next(), parts.next()) {
            (Some(server), Some(share)) => {
                (format!("//{server}/{share}"), parts.next().unwrap_or(""))
            }
            _ => ("//".to_owned(), unc),
        }
    } else if cleaned.as_bytes().get(1).is_some_and(|b| *b == b':') {
        let drive = &cleaned[..2];
        let rest = cleaned[2..].trim_start_matches('/');
        (format!("{drive}/"), rest)
    } else {
        ("/".to_owned(), cleaned.trim_start_matches('/'))
    };

    let mut stack: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    if prefix.ends_with('/') {
        format!("{prefix}{}", stack.join("/"))
    } else if stack.is_empty() {
        prefix
    } else {
        format!("{prefix}/{}", stack.join("/"))
    }
}

fn strip_root_prefix<'a>(candidate: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        return None;
    }
    let root = root.trim_end_matches('/');
    let effective_root = if root.is_empty() { "/" } else { root };
    if effective_root == "/" {
        return candidate.strip_prefix('/');
    }
    let matches_prefix = if cfg!(any(windows, target_os = "macos")) {
        candidate
            .get(..effective_root.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(effective_root))
    } else {
        candidate.starts_with(effective_root)
    };
    if !matches_prefix {
        return None;
    }
    let rest = &candidate[effective_root.len()..];
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix('/')
    }
}

fn canonicalize_abs_with_existing_ancestor(clean_abs: &str) -> Option<String> {
    let mut cur = Path::new(clean_abs);
    let mut suffix_rev: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(canon) = cur.canonicalize() {
            let mut full = canon;
            for part in suffix_rev.into_iter().rev() {
                full.push(part);
            }
            let raw = strip_extended_prefix(&full.to_string_lossy().replace('\\', "/"));
            return Some(lexical_clean_abs(&raw));
        }
        let name = cur.file_name()?;
        suffix_rev.push(name);
        cur = cur.parent()?;
    }
}

/// Normalize a raw path from tool inputs into a clean repo-relative POSIX path,
/// resolving relative paths against `cwd` (or `project_root`) before bounds checking.
pub fn normalize_repo_path_from_cwd(
    raw: &str,
    project_root: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let slash_raw = strip_extended_prefix(&trimmed.replace('\\', "/"));
    if let Some(root) = project_root {
        let combined_abs = if is_abs_slash_path(&slash_raw) {
            slash_raw
        } else {
            let base = cwd.unwrap_or(root);
            let base_str = strip_extended_prefix(&base.to_string_lossy().replace('\\', "/"));
            format!("{}/{}", base_str.trim_end_matches('/'), slash_raw)
        };
        let clean_cand = lexical_clean_abs(&combined_abs);
        let root_str = strip_extended_prefix(&root.to_string_lossy().replace('\\', "/"));
        let clean_root = lexical_clean_abs(&root_str);
        if let Some(rel) = strip_root_prefix(&clean_cand, &clean_root) {
            return Some(rel.to_owned());
        }
        let canon_root_opt = root.canonicalize().ok().map(|canon_root| {
            let canon_str = strip_extended_prefix(&canon_root.to_string_lossy().replace('\\', "/"));
            lexical_clean_abs(&canon_str)
        });
        if let Some(clean_canon) = canon_root_opt.as_deref()
            && let Some(rel) = strip_root_prefix(&clean_cand, clean_canon)
        {
            return Some(rel.to_owned());
        }
        if let Some(canon_cand) = canonicalize_abs_with_existing_ancestor(&clean_cand) {
            if let Some(rel) = strip_root_prefix(&canon_cand, &clean_root) {
                return Some(rel.to_owned());
            }
            if let Some(clean_canon) = canon_root_opt.as_deref()
                && let Some(rel) = strip_root_prefix(&canon_cand, clean_canon)
            {
                return Some(rel.to_owned());
            }
        }
        return None;
    }

    if is_abs_slash_path(&slash_raw) {
        return None;
    }
    let mut stack = Vec::new();
    for part in slash_raw.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    Some(stack.join("/"))
}

/// Normalize a raw path from tool inputs into a clean repo-relative POSIX path.
/// Returns `None` for empty paths, absolute paths outside `project_root`, or `..` escapes above root.
pub fn normalize_repo_path(raw: &str, project_root: Option<&Path>) -> Option<String> {
    normalize_repo_path_from_cwd(raw, project_root, project_root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_paths_use_portable_slash_separators() {
        assert!(validate_relative_path("checks/api", "path").is_ok());
        for invalid in ["checks\\api", "checks//api", "./checks", "checks/../api"] {
            assert!(
                validate_relative_path(invalid, "path").is_err(),
                "{invalid}"
            );
        }
        for invalid in ["con", "docs/NUL.md", "tools/name.", "tools/a<b"] {
            assert!(
                validate_relative_path(invalid, "path").is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn glob_and_repo_path_normalization_handle_tricky_inputs() {
        assert!(glob_match(".env*", ".env"));
        assert!(glob_match(".env*", ".env.local"));
        assert!(!glob_match(".env*", "sub/.env"));
        assert!(glob_match("**/.env*", "sub/deep/.env.prod"));
        assert!(glob_match("**/*.pem", "cert.pem"));
        assert!(glob_match("**/*.pem", "infra/tls/server.pem"));
        assert!(glob_match(
            ".github/workflows/**",
            ".github/workflows/ci.yml"
        ));
        assert!(glob_match("src/?.rs", "src/a.rs"));
        assert!(!glob_match("src/?.rs", "src/ab.rs"));
        assert!(tool_glob_match("Read_*", "read_file"));
        assert!(!wildcard_match(
            "a*a*a*a*a*a*a*b",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            false
        ));

        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            normalize_repo_path("./safe/../.env", Some(root.path())).as_deref(),
            Some(".env")
        );
        assert_eq!(
            normalize_repo_path("infra\\prod\\main.tf", Some(root.path())).as_deref(),
            Some("infra/prod/main.tf")
        );
        assert_eq!(
            normalize_repo_path("../outside/.env", Some(root.path())),
            None
        );
        let abs = root.path().join("secrets/id_rsa");
        assert_eq!(
            normalize_repo_path(&abs.display().to_string(), Some(root.path())).as_deref(),
            Some("secrets/id_rsa")
        );
        let outside = root.path().with_file_name("other-repo/.env");
        assert_eq!(
            normalize_repo_path(&outside.display().to_string(), Some(root.path())),
            None
        );

        let root_name = root.path().file_name().unwrap().to_string_lossy();
        let reentry = format!("../{root_name}/.env");
        assert_eq!(
            normalize_repo_path(&reentry, Some(root.path())).as_deref(),
            Some(".env")
        );
        let abs_reentry = format!(
            "{}/../{root_name}/.env",
            root.path().to_string_lossy().replace('\\', "/")
        );
        assert_eq!(
            normalize_repo_path(&abs_reentry, Some(root.path())).as_deref(),
            Some(".env")
        );
        let sub_cwd = root.path().join("infra/prod");
        assert_eq!(
            normalize_repo_path_from_cwd("main.tf", Some(root.path()), Some(&sub_cwd)).as_deref(),
            Some("infra/prod/main.tf")
        );
        assert_eq!(
            normalize_repo_path_from_cwd("../../.env", Some(root.path()), Some(&sub_cwd))
                .as_deref(),
            Some(".env")
        );
        assert_eq!(
            strip_extended_prefix("//?/UNC/srv/share/.env"),
            "//srv/share/.env"
        );
        assert_eq!(strip_extended_prefix("//./D:/repo/.env"), "D:/repo/.env");
        if cfg!(windows) {
            assert!(glob_match(".env", ".env."));
        }
        let canon_root = root.path().canonicalize().unwrap();
        assert_eq!(
            normalize_repo_path_from_cwd("./sub/../.env", Some(&canon_root), Some(root.path()))
                .as_deref(),
            Some(".env")
        );
        #[cfg(unix)]
        {
            let link_parent = tempfile::tempdir().unwrap();
            let link_dir = link_parent.path().join("alias-root");
            std::os::unix::fs::symlink(&canon_root, &link_dir).unwrap();
            assert_eq!(
                normalize_repo_path_from_cwd("./sub/../.env", Some(&canon_root), Some(&link_dir))
                    .as_deref(),
                Some(".env")
            );
        }
    }
}
