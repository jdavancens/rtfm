//! Turn a link destination into something the viewer can act on.
//!
//! `render/` keeps destinations as raw strings, because it has no base
//! directory. Resolution happens here, where the directory of the containing
//! file is known.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// Another file on disk, with an optional heading to jump to.
    LocalFile {
        path: PathBuf,
        anchor: Option<String>,
    },
    /// A heading in the current document.
    Anchor(String),
    /// Anything with a scheme. rtfm shows it but does not open it.
    External(String),
}

/// Normalize `.` and `..` without touching the filesystem.
///
/// `canonicalize` is deliberately avoided. It resolves symlinks, which breaks
/// a symlinked document tree, and it fails outright on a path that does not
/// exist yet.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                // Only pop a real directory name. Keep `..` that would climb
                // above the root.
                match out.components().next_back() {
                    Some(Component::Normal(_)) => {
                        out.pop();
                    }
                    _ => out.push(".."),
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether a destination carries a URL scheme.
///
/// A single letter before the colon is a Windows drive, not a scheme, so it
/// does not count.
fn has_scheme(dest: &str) -> bool {
    match dest.find(':') {
        Some(i) if i > 1 => dest[..i]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.'),
        _ => false,
    }
}

/// Decode the few percent escapes that appear in markdown link paths.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Resolve a raw link destination against the directory holding the document.
pub fn resolve(dest: &str, base_dir: &Path) -> LinkTarget {
    if let Some(anchor) = dest.strip_prefix('#') {
        return LinkTarget::Anchor(anchor.to_string());
    }
    if has_scheme(dest) {
        return LinkTarget::External(dest.to_string());
    }

    // Split the fragment before resolving, so `#` never lands in a path.
    let (path_part, anchor) = match dest.split_once('#') {
        Some((p, a)) => (p, Some(a.to_string())),
        None => (dest, None),
    };

    let decoded = percent_decode(path_part);
    let raw = Path::new(&decoded);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        base_dir.join(raw)
    };

    LinkTarget::LocalFile {
        path: normalize(&joined),
        anchor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(dest: &str, base: &str) -> (PathBuf, Option<String>) {
        match resolve(dest, Path::new(base)) {
            LinkTarget::LocalFile { path, anchor } => (path, anchor),
            other => panic!("expected a local file, got {other:?}"),
        }
    }

    #[test]
    fn a_relative_link_resolves_against_the_document_directory() {
        let (path, anchor) = local("./b.md", "/docs");
        assert_eq!(path, PathBuf::from("/docs/b.md"));
        assert_eq!(anchor, None);
    }

    #[test]
    fn a_bare_relative_link_resolves_too() {
        assert_eq!(local("b.md", "/docs").0, PathBuf::from("/docs/b.md"));
    }

    #[test]
    fn a_parent_link_climbs_one_directory() {
        assert_eq!(
            local("../up.md", "/docs/sub").0,
            PathBuf::from("/docs/up.md")
        );
    }

    #[test]
    fn an_absolute_link_is_kept() {
        assert_eq!(local("/etc/a.md", "/docs").0, PathBuf::from("/etc/a.md"));
    }

    #[test]
    fn a_fragment_is_split_from_the_path() {
        let (path, anchor) = local("./b.md#a-section", "/docs");
        assert_eq!(path, PathBuf::from("/docs/b.md"));
        assert_eq!(anchor.as_deref(), Some("a-section"));
    }

    #[test]
    fn a_bare_fragment_is_a_local_anchor() {
        assert_eq!(
            resolve("#a-section", Path::new("/docs")),
            LinkTarget::Anchor("a-section".into())
        );
    }

    #[test]
    fn a_url_is_external() {
        for url in [
            "https://example.com",
            "http://example.com/x",
            "mailto:a@b.c",
            "ftp://host/f",
        ] {
            assert!(
                matches!(resolve(url, Path::new("/docs")), LinkTarget::External(_)),
                "{url} should be external"
            );
        }
    }

    #[test]
    fn a_windows_style_drive_is_not_mistaken_for_a_scheme() {
        // A single letter before the colon is a drive, not a scheme.
        assert!(matches!(
            resolve("c:/docs/a.md", Path::new("/docs")),
            LinkTarget::LocalFile { .. }
        ));
    }

    #[test]
    fn a_path_that_does_not_exist_still_resolves() {
        // Resolution is lexical, so a missing file is not an error here.
        assert_eq!(
            local("./nope/never.md", "/docs").0,
            PathBuf::from("/docs/nope/never.md")
        );
    }

    #[test]
    fn normalize_removes_current_directory_parts() {
        assert_eq!(normalize(Path::new("/a/./b/./c")), PathBuf::from("/a/b/c"));
    }

    #[test]
    fn normalize_collapses_parent_parts() {
        assert_eq!(normalize(Path::new("/a/b/../c")), PathBuf::from("/a/c"));
        assert_eq!(normalize(Path::new("/a/b/../../c")), PathBuf::from("/c"));
    }

    #[test]
    fn a_percent_encoded_space_is_decoded() {
        assert_eq!(
            local("./my%20file.md", "/docs").0,
            PathBuf::from("/docs/my file.md")
        );
    }
}
