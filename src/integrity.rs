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
}
