//! Convert a `pulldown-cmark` event stream into styled lines.

use super::table::{Align, Table};
use super::{LineKind, Link, LinkId, RLine, RSpan, RenderedDoc, Role};
use super::{code, diagram, math, table, wrap};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::HashMap;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// Drawn once per nesting level in front of a quoted line.
const QUOTE_GUTTER: &str = "│ ";
/// Columns added for each level of list nesting.
const LIST_INDENT: usize = 2;

/// The `pulldown-cmark` options rtfm enables.
pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
}

pub fn render(source: &str, width: usize) -> RenderedDoc {
    let mut builder = Builder::new(source, width);
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        builder.event(event, range);
    }
    builder.finish()
}

/// A GitHub-style heading slug, used as an anchor target.
fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if c == ' ' || c == '-' || c == '_' {
            out.push('-');
        }
    }
    out
}

fn convert_align(a: &pulldown_cmark::Alignment) -> Align {
    match a {
        pulldown_cmark::Alignment::Right => Align::Right,
        pulldown_cmark::Alignment::Center => Align::Center,
        _ => Align::Left,
    }
}

struct ListCtx {
    /// The next number for an ordered list, or `None` for a bullet list.
    next: Option<u64>,
}

struct Builder<'a> {
    source: &'a str,
    width: usize,
    lines: Vec<RLine>,
    links: Vec<Link>,
    anchors: HashMap<String, usize>,

    /// Spans of the block being built, before wrapping.
    inline: Vec<RSpan>,
    /// Innermost inline style wins.
    roles: Vec<Role>,
    link_stack: Vec<LinkId>,

    lists: Vec<ListCtx>,
    quote_depth: usize,
    /// The list marker to draw on the first line of the next flush.
    marker: Option<String>,

    block_src: Range<usize>,
    /// Set while inside a fenced or indented code block.
    code: Option<String>,
    /// The language named by the open fence, if any.
    code_lang: String,
    /// Holds the table being collected. Cells cannot be measured until the
    /// whole table has been seen.
    table: Option<Table>,
    /// Set while collecting the header row.
    in_head: bool,
    /// Cells of the row being collected.
    row: Vec<table::Cell>,
    heading_level: Option<u8>,
    heading_text: String,
}

impl<'a> Builder<'a> {
    fn new(source: &'a str, width: usize) -> Self {
        Self {
            source,
            width: width.max(1),
            lines: Vec::new(),
            links: Vec::new(),
            anchors: HashMap::new(),
            inline: Vec::new(),
            roles: Vec::new(),
            link_stack: Vec::new(),
            lists: Vec::new(),
            quote_depth: 0,
            marker: None,
            block_src: 0..0,
            code: None,
            code_lang: String::new(),
            table: None,
            in_head: false,
            row: Vec::new(),
            heading_level: None,
            heading_text: String::new(),
        }
    }

    fn role(&self) -> Role {
        *self.roles.last().unwrap_or(&Role::Text)
    }

    fn quote_width(&self) -> usize {
        self.quote_depth * UnicodeWidthStr::width(QUOTE_GUTTER)
    }

    fn list_indent(&self) -> usize {
        self.lists.len().saturating_sub(1) * LIST_INDENT
    }

    /// Separate top-level blocks with one blank line.
    ///
    /// List items are tight by default, so a block inside a list never adds a
    /// separator.
    fn separate(&mut self) {
        if !self.lists.is_empty() {
            return;
        }
        let previous_has_text = self
            .lines
            .last()
            .is_some_and(|l| l.spans.iter().any(|s| s.role != Role::Quote));
        if !previous_has_text {
            return;
        }

        // Inside a quote the separator keeps the gutter, so the quote reads as
        // one block rather than two.
        let mut spans = Vec::new();
        for _ in 0..self.quote_depth {
            spans.push(RSpan::new(QUOTE_GUTTER, Role::Quote));
        }
        self.lines.push(RLine {
            spans,
            src: self.block_src.clone(),
            kind: LineKind::Flow,
        });
    }

    fn begin_block(&mut self, range: Range<usize>) {
        self.block_src = range;
    }

    fn push_text(&mut self, text: &str) {
        if self.heading_level.is_some() {
            self.heading_text.push_str(text);
        }
        let role = self.role();
        let link = self.link_stack.last().copied();
        match self.inline.last_mut() {
            Some(last) if last.role == role && last.link == link => last.text.push_str(text),
            _ => self.inline.push(RSpan {
                text: text.to_string(),
                role,
                link,
            }),
        }
    }

    /// Wrap the pending spans and append them as lines.
    fn flush(&mut self) {
        if self.inline.is_empty() && self.marker.is_none() {
            return;
        }

        let marker = self.marker.take().unwrap_or_default();
        let marker_w = UnicodeWidthStr::width(marker.as_str());
        let indent = self.list_indent();
        let quote_w = self.quote_width();

        let avail = self
            .width
            .saturating_sub(quote_w + indent + marker_w)
            .max(1);
        let rows = wrap::wrap_spans(&self.inline, avail);

        for (i, row) in rows.into_iter().enumerate() {
            let mut spans = Vec::new();
            for _ in 0..self.quote_depth {
                spans.push(RSpan::new(QUOTE_GUTTER, Role::Quote));
            }
            if indent > 0 {
                spans.push(RSpan::new(" ".repeat(indent), Role::Text));
            }
            if !marker.is_empty() {
                // The marker sits on the first line only. Later lines keep the
                // hanging indent, so the text stays in one column.
                if i == 0 {
                    spans.push(RSpan::new(marker.clone(), Role::ListMarker));
                } else {
                    spans.push(RSpan::new(" ".repeat(marker_w), Role::Text));
                }
            }
            spans.extend(row);
            self.lines.push(RLine {
                spans,
                src: self.block_src.clone(),
                kind: LineKind::Flow,
            });
        }

        self.inline.clear();
    }

    fn push_rule(&mut self) {
        self.separate();
        let mut spans = Vec::new();
        for _ in 0..self.quote_depth {
            spans.push(RSpan::new(QUOTE_GUTTER, Role::Quote));
        }
        let w = self.width.saturating_sub(self.quote_width()).max(1);
        spans.push(RSpan::new("─".repeat(w), Role::Rule));
        self.lines.push(RLine {
            spans,
            src: self.block_src.clone(),
            kind: LineKind::Flow,
        });
    }

    /// Push one preformatted line, keeping any quote gutter.
    fn push_pre(&mut self, text: &str, role: Role) {
        self.push_pre_spans(vec![RSpan::new(text, role)]);
    }

    /// Push one preformatted line made of several spans.
    fn push_pre_spans(&mut self, body: Vec<RSpan>) {
        let mut spans = Vec::new();
        for _ in 0..self.quote_depth {
            spans.push(RSpan::new(QUOTE_GUTTER, Role::Quote));
        }
        let width: usize = body
            .iter()
            .map(|s| UnicodeWidthStr::width(s.text.as_str()))
            .sum();
        spans.extend(body);
        self.lines.push(RLine {
            spans,
            src: self.block_src.clone(),
            kind: LineKind::Pre {
                intrinsic_width: width,
            },
        });
    }

    /// Emit accumulated code as preformatted lines.
    ///
    /// A `mermaid` fence is drawn as text art instead. If it cannot be drawn,
    /// it falls back to a plain code block so the source still reaches the
    /// reader.
    fn flush_code(&mut self) {
        let Some(text) = self.code.take() else { return };

        let lang = std::mem::take(&mut self.code_lang);

        if lang.split_whitespace().next() == Some("mermaid") {
            let avail = self.width.saturating_sub(self.quote_width()).max(1);
            if let Some(art) = diagram::render(&text, avail) {
                for line in art {
                    self.push_pre(&line, Role::Text);
                }
                return;
            }
        }

        let body = text.strip_suffix('\n').unwrap_or(&text);

        // Mark comments and strings when the language is known. Everything
        // else stays plain code.
        if let Some(rows) = code::highlight(body, &lang) {
            for row in rows {
                let spans = row
                    .into_iter()
                    .map(|(text, piece)| {
                        RSpan::new(
                            text,
                            match piece {
                                code::Piece::Comment => Role::CodeComment,
                                code::Piece::Str => Role::CodeString,
                                code::Piece::Plain => Role::Code,
                            },
                        )
                    })
                    .collect();
                self.push_pre_spans(spans);
            }
            return;
        }

        for line in body.split('\n') {
            let mut spans = Vec::new();
            for _ in 0..self.quote_depth {
                spans.push(RSpan::new(QUOTE_GUTTER, Role::Quote));
            }
            spans.push(RSpan::new(line, Role::Code));
            self.lines.push(RLine {
                spans,
                src: self.block_src.clone(),
                kind: LineKind::Pre {
                    intrinsic_width: UnicodeWidthStr::width(line),
                },
            });
        }
    }

    fn event(&mut self, event: Event<'a>, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => {
                if let Some(code) = self.code.as_mut() {
                    code.push_str(&t);
                } else {
                    self.push_text(&t);
                }
            }
            Event::Code(t) => {
                self.roles.push(Role::Code);
                self.push_text(&t);
                self.roles.pop();
            }
            Event::InlineMath(t) => {
                self.roles.push(Role::Math);
                let converted = math::to_unicode(&t);
                self.push_text(&converted);
                self.roles.pop();
            }
            Event::DisplayMath(t) => {
                // Display math is its own block, so it must not join the
                // paragraph around it.
                self.flush();
                self.separate();
                self.roles.push(Role::Math);
                let converted = math::to_unicode(&t);
                self.push_text(converted.trim());
                self.roles.pop();
                self.flush();
            }
            Event::SoftBreak => self.push_text(" "),
            Event::HardBreak => {
                // Emit what is pending, then keep building the same block.
                self.flush();
            }
            Event::Rule => self.push_rule(),
            Event::TaskListMarker(done) => {
                self.marker = Some(if done { "☑ ".into() } else { "☐ ".into() });
            }
            Event::Html(t) | Event::InlineHtml(t) => {
                // Raw HTML has no terminal form. Show it as text.
                let trimmed = t.trim_end_matches('\n');
                if !trimmed.is_empty() {
                    self.push_text(trimmed);
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'a>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => {
                if self.lists.is_empty() {
                    self.separate();
                }
                self.begin_block(range);
            }
            Tag::Heading { level, .. } => {
                self.separate();
                self.begin_block(range);
                let n = level as u8;
                self.heading_level = Some(n);
                self.heading_text.clear();
                self.roles.push(Role::Heading(n));
            }
            // A tight list item holds its text directly, with no paragraph to
            // close it. Any nested block must therefore flush the pending text
            // first, and must do so before the nesting level changes.
            Tag::BlockQuote(_) => {
                self.flush();
                self.separate();
                self.quote_depth += 1;
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                self.separate();
                self.begin_block(range);
                self.code_lang = match &kind {
                    pulldown_cmark::CodeBlockKind::Fenced(lang) => lang.to_string(),
                    pulldown_cmark::CodeBlockKind::Indented => String::new(),
                };
                self.code = Some(String::new());
            }
            Tag::List(first) => {
                self.flush();
                self.separate();
                self.lists.push(ListCtx { next: first });
            }
            Tag::Item => {
                self.begin_block(range);
                let indent = self.list_indent();
                let _ = indent;
                if let Some(ctx) = self.lists.last_mut() {
                    self.marker = Some(match ctx.next {
                        Some(n) => {
                            ctx.next = Some(n + 1);
                            format!("{n}. ")
                        }
                        None => "• ".to_string(),
                    });
                }
            }
            Tag::Table(aligns) => {
                self.flush();
                self.separate();
                self.begin_block(range);
                self.table = Some(Table {
                    aligns: aligns.iter().map(convert_align).collect(),
                    head: Vec::new(),
                    body: Vec::new(),
                });
            }
            Tag::TableHead => {
                self.in_head = true;
                self.row.clear();
            }
            Tag::TableRow => self.row.clear(),
            // Cell text accumulates in `inline`, exactly like a paragraph. It
            // is taken at the end of the cell rather than flushed to a line.
            Tag::TableCell => self.inline.clear(),
            Tag::Emphasis => self.roles.push(Role::Emph),
            Tag::Strong => self.roles.push(Role::Strong),
            Tag::Strikethrough => self.roles.push(Role::Strike),
            Tag::Link { dest_url, .. } => {
                let id = LinkId(self.links.len() as u32);
                self.links.push(Link {
                    id,
                    dest: dest_url.to_string(),
                    label: String::new(),
                });
                self.link_stack.push(id);
                self.roles.push(Role::Link);
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => {
                let at = self.lines.len();
                let key = slug(&self.heading_text);
                self.flush();
                if !key.is_empty() {
                    self.anchors.entry(key).or_insert(at);
                }
                self.roles.pop();
                self.heading_level = None;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            TagEnd::CodeBlock => self.flush_code(),
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => self.flush(),
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.inline);
                self.row.push(cell);
            }
            TagEnd::TableHead => {
                let row = std::mem::take(&mut self.row);
                if let Some(t) = self.table.as_mut() {
                    t.head = row;
                }
                self.in_head = false;
            }
            TagEnd::TableRow => {
                let row = std::mem::take(&mut self.row);
                if let Some(t) = self.table.as_mut()
                    && !self.in_head
                    && !row.is_empty()
                {
                    t.body.push(row);
                }
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    let avail = self.width.saturating_sub(self.quote_width()).max(1);
                    let mut lines = t.layout(avail, self.block_src.clone());
                    if self.quote_depth > 0 {
                        for line in &mut lines {
                            let mut prefixed = Vec::new();
                            for _ in 0..self.quote_depth {
                                prefixed.push(RSpan::new(QUOTE_GUTTER, Role::Quote));
                            }
                            prefixed.append(&mut line.spans);
                            line.spans = prefixed;
                        }
                    }
                    self.lines.extend(lines);
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.roles.pop();
            }
            TagEnd::Link => {
                if let Some(id) = self.link_stack.pop() {
                    // Recover the label from the spans that carry this id.
                    let label: String = self
                        .inline
                        .iter()
                        .filter(|s| s.link == Some(id))
                        .map(|s| s.text.as_str())
                        .collect();
                    if let Some(link) = self.links.get_mut(id.0 as usize) {
                        link.label = label;
                    }
                }
                self.roles.pop();
            }
            _ => {}
        }
    }

    fn finish(mut self) -> RenderedDoc {
        self.flush();
        self.flush_code();
        let _ = self.source;
        RenderedDoc {
            lines: self.lines,
            links: self.links,
            anchors: self.anchors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::LineKind;

    fn plain(md: &str, width: usize) -> String {
        render(md, width).to_plain()
    }

    /// The roles present on a line, in order, with runs collapsed.
    fn roles_on(doc: &RenderedDoc, line: usize) -> Vec<Role> {
        let mut out = Vec::new();
        for s in &doc.lines[line].spans {
            if out.last() != Some(&s.role) {
                out.push(s.role);
            }
        }
        out
    }

    #[test]
    fn a_heading_carries_the_heading_role() {
        let doc = render("# Hi\n", 80);
        assert_eq!(doc.lines[0].spans[0].role, Role::Heading(1));
    }

    #[test]
    fn heading_level_is_kept() {
        let doc = render("### Three\n", 80);
        assert_eq!(doc.lines[0].spans[0].role, Role::Heading(3));
        assert_eq!(doc.lines[0].text(), "Three");
    }

    #[test]
    fn a_paragraph_becomes_a_text_line() {
        assert_eq!(plain("Hello world\n", 80), "Hello world");
    }

    #[test]
    fn blocks_are_separated_by_one_blank_line() {
        assert_eq!(plain("One\n\nTwo\n", 80), "One\n\nTwo");
    }

    #[test]
    fn inline_styles_get_their_own_roles() {
        let doc = render("a *b* **c** `d` ~~e~~\n", 80);
        let got = roles_on(&doc, 0);
        assert!(got.contains(&Role::Emph), "missing Emph in {got:?}");
        assert!(got.contains(&Role::Strong), "missing Strong in {got:?}");
        assert!(got.contains(&Role::Code), "missing Code in {got:?}");
        assert!(got.contains(&Role::Strike), "missing Strike in {got:?}");
        assert_eq!(doc.lines[0].text(), "a b c d e");
    }

    #[test]
    fn a_bullet_list_gets_a_marker() {
        assert_eq!(plain("- one\n- two\n", 80), "• one\n• two");
    }

    #[test]
    fn nested_lists_indent() {
        let md = "- one\n  - deep\n";
        assert_eq!(plain(md, 80), "• one\n  • deep");
    }

    #[test]
    fn an_ordered_list_numbers_its_items() {
        assert_eq!(plain("1. one\n2. two\n", 80), "1. one\n2. two");
    }

    #[test]
    fn a_task_list_shows_its_state() {
        assert_eq!(plain("- [ ] open\n- [x] done\n", 80), "☐ open\n☑ done");
    }

    #[test]
    fn a_blockquote_gets_a_gutter() {
        assert_eq!(plain("> quoted\n", 80), "│ quoted");
    }

    #[test]
    fn a_nested_blockquote_gets_two_gutters() {
        assert_eq!(plain("> > deep\n", 80), "│ │ deep");
    }

    #[test]
    fn a_blank_line_inside_a_quote_keeps_its_gutter() {
        // Without the gutter the quote looks like two separate quotes.
        assert_eq!(plain("> one\n>\n> two\n", 80), "│ one\n│\n│ two");
    }

    #[test]
    fn a_rule_fills_the_width() {
        let doc = render("---\n", 10);
        assert_eq!(doc.lines[0].spans[0].role, Role::Rule);
        assert_eq!(doc.lines[0].text().chars().count(), 10);
    }

    #[test]
    fn a_code_block_is_preformatted_and_does_not_wrap() {
        let md = "```\nlet x = 1234567890;\n```\n";
        let doc = render(md, 8);
        let code: Vec<_> = doc
            .lines
            .iter()
            .filter(|l| matches!(l.kind, LineKind::Pre { .. }))
            .collect();
        assert_eq!(code.len(), 1, "expected one preformatted line");
        assert_eq!(code[0].text(), "let x = 1234567890;");
    }

    const TABLE_MD: &str = "\
| Feature | Status | Notes |
|---|:---:|---:|
| Markdown | done | core |
| Math | done | inline |
";

    #[test]
    fn a_table_is_drawn_with_borders() {
        let doc = render(TABLE_MD, 80);
        let plain = doc.to_plain();
        assert!(plain.contains('┌'), "no top border in:\n{plain}");
        assert!(plain.contains('├'), "no header separator in:\n{plain}");
        assert!(plain.contains('└'), "no bottom border in:\n{plain}");
    }

    #[test]
    fn table_cells_are_not_run_together() {
        // Before the table layout existed, every cell merged into one line.
        let doc = render(TABLE_MD, 80);
        assert!(
            !doc.to_plain().contains("FeatureStatus"),
            "cells ran together:\n{}",
            doc.to_plain()
        );
    }

    #[test]
    fn table_alignment_is_honoured() {
        let doc = render(TABLE_MD, 80);
        let row = doc
            .lines
            .iter()
            .find(|l| l.text().contains("Markdown"))
            .expect("a body row");
        // The third column is right aligned, so its content ends flush right.
        assert!(
            row.text().trim_end().ends_with("core │"),
            "got: {:?}",
            row.text()
        );
    }

    #[test]
    fn a_table_never_exceeds_the_width() {
        for width in [20usize, 30, 48, 80] {
            let doc = render(TABLE_MD, width);
            for line in &doc.lines {
                let w = unicode_width::UnicodeWidthStr::width(line.text().as_str());
                assert!(
                    w <= width,
                    "at width {width} a table line used {w}: {:?}",
                    line.text()
                );
            }
        }
    }

    #[test]
    fn a_link_inside_a_table_cell_is_recorded() {
        let md = "| A |\n|---|\n| [docs](./a.md) |\n";
        let doc = render(md, 80);
        assert_eq!(doc.links.len(), 1);
        assert_eq!(doc.links[0].dest, "./a.md");
        assert!(
            doc.lines
                .iter()
                .flat_map(|l| &l.spans)
                .any(|s| s.link == Some(doc.links[0].id)),
            "the link id never reached the rendered cell"
        );
    }

    /// Roles of the spans on the first preformatted line.
    fn code_roles(md: &str) -> Vec<(String, Role)> {
        let doc = render(md, 80);
        doc.lines
            .iter()
            .find(|l| matches!(l.kind, LineKind::Pre { .. }))
            .expect("a code line")
            .spans
            .iter()
            .map(|s| (s.text.clone(), s.role))
            .collect()
    }

    #[test]
    fn a_comment_in_a_code_block_gets_its_own_role() {
        let got = code_roles("```rust\nlet x = 1; // note\n```\n");
        assert_eq!(got.last().unwrap().1, Role::CodeComment);
        assert_eq!(got.last().unwrap().0, "// note");
    }

    #[test]
    fn a_string_in_a_code_block_gets_its_own_role() {
        let got = code_roles("```rust\nlet s = \"hi\";\n```\n");
        assert!(
            got.iter()
                .any(|(t, r)| *r == Role::CodeString && t == "\"hi\""),
            "got {got:?}"
        );
    }

    #[test]
    fn an_unknown_language_leaves_code_plain() {
        let got = code_roles("```brainfuck\n+++ // not a comment\n```\n");
        assert!(
            got.iter().all(|(_, r)| *r == Role::Code),
            "unknown language should not be highlighted: {got:?}"
        );
    }

    #[test]
    fn a_fence_with_no_language_leaves_code_plain() {
        let got = code_roles("```\nlet x = 1; // note\n```\n");
        assert!(got.iter().all(|(_, r)| *r == Role::Code), "got {got:?}");
    }

    #[test]
    fn highlighting_does_not_change_the_text() {
        let md = "```rust\nfn main() { /* a */ let s = \"x\"; }\n```\n";
        let doc = render(md, 200);
        let line = doc
            .lines
            .iter()
            .find(|l| matches!(l.kind, LineKind::Pre { .. }))
            .expect("a code line");
        assert_eq!(line.text(), "fn main() { /* a */ let s = \"x\"; }");
    }

    #[test]
    fn a_highlighted_code_block_still_clips_rather_than_wraps() {
        let md = "```rust\nlet s = \"a very long string that exceeds the width\";\n```\n";
        let doc = render(md, 10);
        let pre: Vec<_> = doc
            .lines
            .iter()
            .filter(|l| matches!(l.kind, LineKind::Pre { .. }))
            .collect();
        assert_eq!(pre.len(), 1, "code must stay on one line");
    }

    #[test]
    fn a_mermaid_fence_becomes_text_art() {
        let md = "```mermaid\ngraph LR; A[Build] --> B[Test]\n```\n";
        let doc = render(md, 80);
        let plain = doc.to_plain();
        assert!(plain.contains('┌'), "expected box drawing, got:\n{plain}");
        assert!(plain.contains("Build"), "got:\n{plain}");
        // The source must not also be shown.
        assert!(!plain.contains("graph LR"), "source leaked:\n{plain}");
    }

    #[test]
    fn mermaid_art_is_preformatted() {
        let md = "```mermaid\ngraph LR; A[Build] --> B[Test]\n```\n";
        let doc = render(md, 80);
        assert!(
            doc.lines
                .iter()
                .any(|l| matches!(l.kind, LineKind::Pre { .. })),
            "diagram art must clip, not wrap"
        );
    }

    #[test]
    fn an_unrenderable_mermaid_fence_falls_back_to_a_code_block() {
        let md = "```mermaid\nnot a diagram at all\n```\n";
        let doc = render(md, 80);
        let plain = doc.to_plain();
        assert!(
            plain.contains("not a diagram at all"),
            "the source must still be shown, got:\n{plain}"
        );
    }

    #[test]
    fn a_plain_code_fence_is_not_treated_as_a_diagram() {
        let md = "```\ngraph LR; A[Build] --> B[Test]\n```\n";
        let doc = render(md, 80);
        assert!(doc.to_plain().contains("graph LR"));
        assert!(!doc.to_plain().contains('┌'));
    }

    #[test]
    fn inline_math_is_converted_and_marked() {
        let doc = render("value $x^2 + \\alpha$ here\n", 80);
        assert_eq!(doc.lines[0].text(), "value x² + α here");
        assert!(
            roles_on(&doc, 0).contains(&Role::Math),
            "math span not marked"
        );
    }

    #[test]
    fn display_math_stands_on_its_own_line() {
        let doc = render("before\n\n$$\\sum_{i=0}^{n}$$\n\nafter\n", 80);
        let plain = doc.to_plain();
        assert!(plain.contains("∑ᵢ₌₀ⁿ"), "got: {plain}");
        // It must not be merged into the paragraphs around it.
        let math_line = doc
            .lines
            .iter()
            .find(|l| l.text().contains("∑"))
            .expect("a line with the sum");
        assert_eq!(math_line.text().trim(), "∑ᵢ₌₀ⁿ");
    }

    #[test]
    fn math_is_never_silently_dropped() {
        // An unconvertible expression must still reach the reader.
        let doc = render("see $\\weird{q}$ ok\n", 80);
        assert!(
            doc.to_plain().contains("\\weird{q}"),
            "got: {}",
            doc.to_plain()
        );
    }

    #[test]
    fn a_link_records_its_destination() {
        let doc = render("see [docs](./a.md) now\n", 80);
        assert_eq!(doc.links.len(), 1);
        assert_eq!(doc.links[0].dest, "./a.md");
        assert_eq!(doc.links[0].label, "docs");
    }

    #[test]
    fn every_fragment_of_a_link_carries_its_id() {
        let doc = render("see [docs](./a.md) now\n", 80);
        let id = doc.links[0].id;
        let tagged: String = doc.lines[0]
            .spans
            .iter()
            .filter(|s| s.link == Some(id))
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(tagged, "docs");
    }

    #[test]
    fn headings_build_github_style_anchors() {
        let doc = render("# Hello World\n\n## A B\n", 80);
        assert!(
            doc.anchors.contains_key("hello-world"),
            "anchors: {:?}",
            doc.anchors
        );
        assert!(doc.anchors.contains_key("a-b"));
    }

    #[test]
    fn a_long_paragraph_wraps_within_the_width() {
        let md = "alpha bravo charlie delta echo foxtrot golf hotel india\n";
        let doc = render(md, 20);
        assert!(doc.lines.len() > 1, "expected the text to wrap");
        for line in &doc.lines {
            assert!(
                line.text().chars().count() <= 20,
                "line too wide: {:?}",
                line.text()
            );
        }
    }

    #[test]
    fn wrapping_keeps_every_word() {
        let md = "alpha bravo charlie delta echo foxtrot golf hotel india\n";
        let doc = render(md, 20);
        let joined = doc
            .lines
            .iter()
            .map(|l| l.text().trim().to_string())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            joined.split_whitespace().collect::<Vec<_>>(),
            md.split_whitespace().collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_break_between_two_spans_still_wraps() {
        // `**bold**text` has no space at the span boundary, so a span-by-span
        // wrapper would break here incorrectly.
        let doc = render("**aaaa**bbbb cccc\n", 9);
        assert_eq!(doc.lines[0].text(), "aaaabbbb");
        assert_eq!(doc.lines[1].text(), "cccc");
    }
}
