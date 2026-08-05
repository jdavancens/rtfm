//! Turn markdown source into styled lines.
//!
//! This module is pure. It performs no file access and no terminal access, and
//! it does not depend on `ratatui`. That keeps every hard problem here —
//! wrapping, tables, math, diagrams — testable without a terminal.

pub mod diagram;
pub mod markdown;
pub mod math;
pub mod table;
pub mod wrap;

use std::collections::HashMap;
use std::ops::Range;

/// What a span means. `theme.rs` turns this into a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Text,
    Emph,
    Strong,
    Strike,
    Code,
    Heading(u8),
    Link,
    ListMarker,
    Quote,
    Rule,
    Math,
    TableRule,
}

impl Role {
    /// Every role, so the theme test can check them all.
    pub const ALL: &'static [Role] = &[
        Role::Text,
        Role::Emph,
        Role::Strong,
        Role::Strike,
        Role::Code,
        Role::Heading(1),
        Role::Heading(2),
        Role::Heading(3),
        Role::Heading(4),
        Role::Heading(5),
        Role::Heading(6),
        Role::Link,
        Role::ListMarker,
        Role::Quote,
        Role::Rule,
        Role::Math,
        Role::TableRule,
    ];
}

/// Identifies a link across wrapping.
///
/// A wrapped link covers several spans on several lines. Every fragment
/// carries the same id, so focus highlighting needs no index arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LinkId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub id: LinkId,
    /// The raw destination. `app/` resolves it, because only `app/` knows the
    /// base directory.
    pub dest: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RSpan {
    pub text: String,
    pub role: Role,
    pub link: Option<LinkId>,
}

impl RSpan {
    pub fn new(text: impl Into<String>, role: Role) -> Self {
        Self {
            text: text.into(),
            role,
            link: None,
        }
    }
}

/// Whether a line reflows or clips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Prose. Wraps to the viewport width.
    Flow,
    /// Preformatted. Clips horizontally, because breaking it changes meaning.
    Pre { intrinsic_width: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RLine {
    pub spans: Vec<RSpan>,
    /// Byte range in the source. The scroll position anchors to this, so a
    /// re-wrap or a reload keeps the reader in place.
    pub src: Range<usize>,
    pub kind: LineKind,
}

impl RLine {
    pub fn blank(src: Range<usize>) -> Self {
        Self {
            spans: Vec::new(),
            src,
            kind: LineKind::Flow,
        }
    }

    /// The plain text of the line, with no styling.
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderedDoc {
    pub lines: Vec<RLine>,
    /// Indexed by `LinkId`.
    pub links: Vec<Link>,
    /// GitHub-style heading slug to line index.
    pub anchors: HashMap<String, usize>,
}

impl Role {
    /// A single character standing for this role in a role map.
    pub fn tag(self) -> char {
        match self {
            Role::Text => '.',
            Role::Emph => 'e',
            Role::Strong => 's',
            Role::Strike => 'x',
            Role::Code => 'c',
            Role::Heading(_) => 'h',
            Role::Link => 'l',
            Role::ListMarker => 'k',
            Role::Quote => 'q',
            Role::Rule => 'r',
            Role::Math => 'm',
            Role::TableRule => 't',
        }
    }
}

impl RenderedDoc {
    /// The whole document as plain text, one line per row.
    ///
    /// Snapshot tests use this, so they stay free of styling.
    pub fn to_plain(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text().trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The same geometry as `to_plain`, with one character per cell naming the
    /// role that styles it.
    ///
    /// This snapshots styling as a picture, so a diff stays readable. Snapshot
    /// a `Style` and the diff becomes unreadable noise.
    pub fn to_role_map(&self) -> String {
        self.lines
            .iter()
            .map(|line| {
                let mut row = String::new();
                for span in &line.spans {
                    let tag = span.role.tag();
                    let w = unicode_width::UnicodeWidthStr::width(span.text.as_str());
                    // A space stays blank, so indentation reads correctly.
                    for g in span.text.chars() {
                        if g == ' ' {
                            row.push(' ');
                        } else {
                            row.push(tag);
                        }
                    }
                    // Keep the map aligned when a grapheme is wider than one
                    // cell.
                    let printed = span.text.chars().count();
                    for _ in printed..w {
                        row.push(tag);
                    }
                }
                row.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Columns a tab expands to.
const TAB_STOP: usize = 4;

/// Make source text safe to draw.
///
/// `ratatui` does not sanitize span text, so a raw ESC byte in a `.md` file
/// would reach the terminal and could corrupt the screen or move the cursor.
/// Control characters are dropped, CRLF is normalized, and tabs are expanded
/// so width maths stays correct.
pub fn sanitize(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut col = 0usize;
    for c in source.chars() {
        match c {
            '\n' => {
                out.push('\n');
                col = 0;
            }
            '\r' => {}
            '\t' => {
                let pad = TAB_STOP - (col % TAB_STOP);
                out.extend(std::iter::repeat_n(' ', pad));
                col += pad;
            }
            // Drop C0 and DEL. They have no printable form and ESC would be
            // read by the terminal as the start of a command.
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {}
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

/// Render markdown source to styled lines at the given width.
///
/// The source is sanitized first, so callers may pass raw file contents.
pub fn render(source: &str, width: usize) -> RenderedDoc {
    markdown::render(&sanitize(source), width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_bytes_are_removed() {
        assert_eq!(sanitize("a\x1b[31mb"), "a[31mb");
    }

    #[test]
    fn carriage_returns_are_removed() {
        assert_eq!(sanitize("a\r\nb"), "a\nb");
    }

    #[test]
    fn tabs_expand_to_the_next_stop() {
        assert_eq!(sanitize("a\tb"), "a   b");
        assert_eq!(sanitize("\tx"), "    x");
    }

    #[test]
    fn a_tab_stop_resets_on_each_line() {
        assert_eq!(sanitize("ab\tc\nabc\td"), "ab  c\nabc d");
    }

    #[test]
    fn newlines_survive() {
        assert_eq!(sanitize("a\nb\n"), "a\nb\n");
    }

    #[test]
    fn a_document_with_an_escape_byte_renders_without_it() {
        let doc = render("# Hi\x1b[31m\n", 80);
        assert!(!doc.to_plain().contains('\x1b'));
    }
}
