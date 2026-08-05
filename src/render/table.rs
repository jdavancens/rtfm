//! Lay out a GFM table.
//!
//! `pulldown-cmark` streams table cells as nested events, so the whole table
//! must be buffered before any column can be measured. No other block needs
//! this two-phase pass, which is why it lives in its own module.
//!
//! Phase one collects cells. Phase two measures each column, shares the width
//! budget, wraps every cell, sets the row height to the tallest cell, and
//! re-emits the borders once per visual row.

use super::wrap;
use super::{LineKind, RLine, RSpan, Role};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One cell, already reduced to styled spans.
pub type Cell = Vec<RSpan>;

#[derive(Debug, Default, Clone)]
pub struct Table {
    pub aligns: Vec<Align>,
    pub head: Vec<Cell>,
    pub body: Vec<Vec<Cell>>,
}

impl Table {
    pub fn columns(&self) -> usize {
        self.head
            .len()
            .max(self.body.iter().map(Vec::len).max().unwrap_or(0))
    }

    /// Lay the table out to `width` columns.
    pub fn layout(&self, width: usize, src: Range<usize>) -> Vec<RLine> {
        let cols = self.columns();
        if cols == 0 {
            return Vec::new();
        }

        let widths = self.column_widths(cols, width);
        let mut lines = Vec::new();

        lines.push(border(&widths, '┌', '┬', '┐', &src));
        if !self.head.is_empty() {
            self.push_row(&mut lines, &self.head, &widths, &src);
            if !self.body.is_empty() {
                lines.push(border(&widths, '├', '┼', '┤', &src));
            }
        }
        for row in &self.body {
            self.push_row(&mut lines, row, &widths, &src);
        }
        lines.push(border(&widths, '└', '┴', '┘', &src));

        lines
    }

    fn align_of(&self, col: usize) -> Align {
        self.aligns.get(col).copied().unwrap_or(Align::Left)
    }

    fn cells_in_column(&self, col: usize) -> impl Iterator<Item = &Cell> {
        self.head
            .get(col)
            .into_iter()
            .chain(self.body.iter().filter_map(move |r| r.get(col)))
    }

    /// Share the width budget between the columns.
    ///
    /// The natural width is used when it fits. Otherwise the slack above each
    /// column's minimum is shared in proportion to how much each column wants,
    /// so a wide column gives up more than a narrow one.
    fn column_widths(&self, cols: usize, width: usize) -> Vec<usize> {
        // Each column costs a leading space, its content, a trailing space and
        // a border, plus one border at the far left.
        let overhead = cols * 3 + 1;
        let budget = width.saturating_sub(overhead).max(cols);

        let natural: Vec<usize> = (0..cols)
            .map(|c| {
                self.cells_in_column(c)
                    .map(|cell| wrap::display_width(cell))
                    .max()
                    .unwrap_or(0)
                    .max(1)
            })
            .collect();

        if natural.iter().sum::<usize>() <= budget {
            return natural;
        }

        // The minimum is the longest single word, so words break only when
        // even that does not fit.
        let minimum: Vec<usize> = (0..cols)
            .map(|c| {
                self.cells_in_column(c)
                    .map(longest_word)
                    .max()
                    .unwrap_or(1)
                    .max(1)
            })
            .collect();

        let min_total: usize = minimum.iter().sum();
        if min_total > budget {
            // Not even the minimums fit. Share the budget evenly.
            let base = budget / cols;
            let mut rest = budget % cols;
            return (0..cols)
                .map(|_| {
                    let extra = usize::from(rest > 0);
                    rest = rest.saturating_sub(1);
                    (base + extra).max(1)
                })
                .collect();
        }

        let slack = budget - min_total;
        let want: Vec<usize> = (0..cols)
            .map(|c| natural[c].saturating_sub(minimum[c]))
            .collect();
        let want_total: usize = want.iter().sum();
        if want_total == 0 {
            return minimum;
        }

        let mut widths: Vec<usize> = (0..cols)
            .map(|c| minimum[c] + slack * want[c] / want_total)
            .collect();

        // Hand out the rounding remainder, widest column first.
        let mut left = budget - widths.iter().sum::<usize>();
        let mut order: Vec<usize> = (0..cols).collect();
        order.sort_by_key(|&c| std::cmp::Reverse(want[c]));
        for &c in order.iter().cycle().take(left) {
            widths[c] += 1;
        }
        left = 0;
        let _ = left;

        widths
    }

    fn push_row(&self, out: &mut Vec<RLine>, row: &[Cell], widths: &[usize], src: &Range<usize>) {
        let empty: Cell = Vec::new();

        // Wrap every cell first. The row is as tall as the tallest cell.
        let wrapped: Vec<Vec<Vec<RSpan>>> = widths
            .iter()
            .enumerate()
            .map(|(c, &w)| wrap::wrap_spans(row.get(c).unwrap_or(&empty), w))
            .collect();
        let height = wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1);

        for line_idx in 0..height {
            let mut spans = vec![RSpan::new("│", Role::TableRule)];
            for (c, &w) in widths.iter().enumerate() {
                let blank: Vec<RSpan> = Vec::new();
                let piece = wrapped[c].get(line_idx).unwrap_or(&blank);
                spans.push(RSpan::new(" ", Role::Text));
                spans.extend(pad(piece, w, self.align_of(c)));
                spans.push(RSpan::new(" ", Role::Text));
                spans.push(RSpan::new("│", Role::TableRule));
            }
            let text: String = spans.iter().map(|s| s.text.as_str()).collect();
            out.push(RLine {
                spans,
                src: src.clone(),
                kind: LineKind::Pre {
                    intrinsic_width: UnicodeWidthStr::width(text.as_str()),
                },
            });
        }
    }
}

/// The longest unbreakable run in a cell.
fn longest_word(cell: &Cell) -> usize {
    let text: String = cell.iter().map(|s| s.text.as_str()).collect();
    text.split_whitespace()
        .map(UnicodeWidthStr::width)
        .max()
        .unwrap_or(1)
}

/// Pad a wrapped cell line out to the column width.
fn pad(piece: &[RSpan], width: usize, align: Align) -> Vec<RSpan> {
    let used = wrap::display_width(piece);
    let slack = width.saturating_sub(used);
    let (before, after) = match align {
        Align::Left => (0, slack),
        Align::Right => (slack, 0),
        Align::Center => (slack / 2, slack - slack / 2),
    };

    let mut out = Vec::new();
    if before > 0 {
        out.push(RSpan::new(" ".repeat(before), Role::Text));
    }
    out.extend(piece.iter().cloned());
    if after > 0 {
        out.push(RSpan::new(" ".repeat(after), Role::Text));
    }
    out
}

fn border(widths: &[usize], left: char, mid: char, right: char, src: &Range<usize>) -> RLine {
    let mut text = String::new();
    text.push(left);
    for (i, w) in widths.iter().enumerate() {
        if i > 0 {
            text.push(mid);
        }
        for _ in 0..(w + 2) {
            text.push('─');
        }
    }
    text.push(right);

    let intrinsic_width = UnicodeWidthStr::width(text.as_str());
    RLine {
        spans: vec![RSpan::new(text, Role::TableRule)],
        src: src.clone(),
        kind: LineKind::Pre { intrinsic_width },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(text: &str) -> Cell {
        vec![RSpan::new(text, Role::Text)]
    }

    fn simple() -> Table {
        Table {
            aligns: vec![Align::Left, Align::Left],
            head: vec![cell("A"), cell("B")],
            body: vec![vec![cell("1"), cell("2")]],
        }
    }

    fn text_of(lines: &[RLine]) -> Vec<String> {
        lines.iter().map(|l| l.text()).collect()
    }

    #[test]
    fn a_table_is_drawn_with_borders() {
        let lines = simple().layout(80, 0..0);
        assert_eq!(
            text_of(&lines),
            vec![
                "┌───┬───┐",
                "│ A │ B │",
                "├───┼───┤",
                "│ 1 │ 2 │",
                "└───┴───┘",
            ]
        );
    }

    #[test]
    fn columns_size_to_their_widest_cell() {
        let t = Table {
            aligns: vec![Align::Left, Align::Left],
            head: vec![cell("Feature"), cell("St")],
            body: vec![vec![cell("x"), cell("done")]],
        };
        let lines = t.layout(80, 0..0);
        assert_eq!(text_of(&lines)[1], "│ Feature │ St   │");
        assert_eq!(text_of(&lines)[3], "│ x       │ done │");
    }

    #[test]
    fn borders_use_the_table_rule_role() {
        let lines = simple().layout(80, 0..0);
        assert_eq!(lines[0].spans[0].role, Role::TableRule);
    }

    #[test]
    fn a_table_is_preformatted_so_it_clips_rather_than_wraps() {
        let lines = simple().layout(80, 0..0);
        assert!(lines.iter().all(|l| matches!(l.kind, LineKind::Pre { .. })));
    }

    #[test]
    fn right_alignment_pads_on_the_left() {
        let t = Table {
            aligns: vec![Align::Right],
            head: vec![cell("Head")],
            body: vec![vec![cell("x")]],
        };
        assert_eq!(text_of(&t.layout(80, 0..0))[3], "│    x │");
    }

    #[test]
    fn center_alignment_splits_the_padding() {
        let t = Table {
            aligns: vec![Align::Center],
            head: vec![cell("Head")],
            body: vec![vec![cell("xx")]],
        };
        assert_eq!(text_of(&t.layout(80, 0..0))[3], "│  xx  │");
    }

    #[test]
    fn a_narrow_budget_shrinks_the_columns() {
        let t = Table {
            aligns: vec![Align::Left, Align::Left],
            head: vec![cell("aaaaaaaaaa"), cell("bbbbbbbbbb")],
            body: vec![vec![cell("cccccccccc"), cell("dddddddddd")]],
        };
        let lines = t.layout(24, 0..0);
        for line in &lines {
            let w = UnicodeWidthStr::width(line.text().as_str());
            assert!(w <= 24, "line used {w} cells: {:?}", line.text());
        }
    }

    #[test]
    fn a_long_cell_wraps_and_the_row_grows_taller() {
        let t = Table {
            aligns: vec![Align::Left, Align::Left],
            head: vec![cell("A"), cell("B")],
            body: vec![vec![cell("one two three four"), cell("x")]],
        };
        let lines = t.layout(22, 0..0);
        // Header, two borders, bottom border, plus more than one body row.
        assert!(lines.len() > 5, "expected a tall row, got {}", lines.len());

        let body: Vec<String> = text_of(&lines)[3..lines.len() - 1].to_vec();
        let joined: String = body.join(" ");
        for word in ["one", "two", "three", "four"] {
            assert!(joined.contains(word), "lost {word} in {body:?}");
        }
    }

    #[test]
    fn every_row_is_the_same_width() {
        let t = Table {
            aligns: vec![Align::Left, Align::Left],
            head: vec![cell("A"), cell("Bbbbb")],
            body: vec![
                vec![cell("one two three four five"), cell("x")],
                vec![cell("y"), cell("z")],
            ],
        };
        let lines = t.layout(30, 0..0);
        let widths: Vec<usize> = lines
            .iter()
            .map(|l| UnicodeWidthStr::width(l.text().as_str()))
            .collect();
        assert!(
            widths.windows(2).all(|w| w[0] == w[1]),
            "ragged table: {widths:?}"
        );
    }

    #[test]
    fn a_ragged_row_is_padded_to_the_column_count() {
        let t = Table {
            aligns: vec![Align::Left, Align::Left],
            head: vec![cell("A"), cell("B")],
            // This row is missing its second cell.
            body: vec![vec![cell("1")]],
        };
        let lines = t.layout(80, 0..0);
        assert_eq!(text_of(&lines)[3], "│ 1 │   │");
    }

    #[test]
    fn a_link_inside_a_cell_keeps_its_id() {
        use super::super::LinkId;
        let mut linked = RSpan::new("docs", Role::Link);
        linked.link = Some(LinkId(7));
        let t = Table {
            aligns: vec![Align::Left],
            head: vec![cell("A")],
            body: vec![vec![vec![linked]]],
        };
        let lines = t.layout(80, 0..0);
        assert!(
            lines
                .iter()
                .flat_map(|l| &l.spans)
                .any(|s| s.link == Some(LinkId(7))),
            "the link id was lost during layout"
        );
    }

    #[test]
    fn a_table_with_no_body_still_draws() {
        let t = Table {
            aligns: vec![Align::Left],
            head: vec![cell("Only")],
            body: vec![],
        };
        let lines = t.layout(80, 0..0);
        assert_eq!(
            text_of(&lines),
            vec!["┌──────┐", "│ Only │", "└──────┘"]
        );
    }
}
