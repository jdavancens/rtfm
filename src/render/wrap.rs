//! Width-aware wrapping.
//!
//! A break opportunity can fall between two spans. `**bold**text` has no space
//! at the boundary, so a span-by-span wrapper would break in the wrong place.
//! This module therefore flattens the spans to graphemes that carry their own
//! role and link, breaks the run, then re-joins the pieces.
//!
//! The grapheme is the unit, not the char. A combining mark or a
//! zero-width-joiner emoji is several chars but one cell group.

use super::{LinkId, RSpan, Role};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// One grapheme with the provenance it must keep across a break.
struct Unit<'a> {
    text: &'a str,
    role: Role,
    link: Option<LinkId>,
    width: usize,
}

/// The display width of a grapheme.
///
/// East-Asian Ambiguous counts as narrow. `unicode-width` reports zero for
/// control and combining sequences, which is what the layout needs.
fn cell_width(g: &str) -> usize {
    UnicodeWidthStr::width(g)
}

/// The display width of a span run.
pub fn display_width(spans: &[RSpan]) -> usize {
    spans
        .iter()
        .map(|s| UnicodeWidthStr::width(s.text.as_str()))
        .sum()
}

fn flatten(spans: &[RSpan]) -> Vec<Unit<'_>> {
    let mut units = Vec::new();
    for span in spans {
        for g in span.text.graphemes(true) {
            units.push(Unit {
                text: g,
                role: span.role,
                link: span.link,
                width: cell_width(g),
            });
        }
    }
    units
}

/// Re-join neighbouring graphemes that share a role and a link.
fn coalesce(units: &[Unit<'_>]) -> Vec<RSpan> {
    let mut out: Vec<RSpan> = Vec::new();
    for u in units {
        match out.last_mut() {
            Some(last) if last.role == u.role && last.link == u.link => {
                last.text.push_str(u.text);
            }
            _ => out.push(RSpan {
                text: u.text.to_string(),
                role: u.role,
                link: u.link,
            }),
        }
    }
    out
}

/// Break a span run into rows no wider than `width`.
///
/// Breaking prefers the last space on the row. A word longer than the whole
/// width is broken where it runs out, because leaving it unbroken would push
/// past the viewport.
pub fn wrap_spans(spans: &[RSpan], width: usize) -> Vec<Vec<RSpan>> {
    let units = flatten(spans);
    if units.is_empty() {
        return vec![Vec::new()];
    }
    if width == 0 {
        return vec![coalesce(&units)];
    }

    let mut rows = Vec::new();
    let mut start = 0;

    while start < units.len() {
        let mut used = 0;
        let mut i = start;
        let mut last_space: Option<usize> = None;

        while i < units.len() {
            let w = units[i].width;
            if used + w > width && i > start {
                break;
            }
            if units[i].text == " " {
                last_space = Some(i);
            }
            used += w;
            i += 1;
        }

        // The rest fits, so this is the final row.
        if i >= units.len() {
            rows.push(coalesce(&units[start..]));
            break;
        }

        // Break at the last space when there is one, otherwise split the word.
        let end = match last_space {
            Some(sp) if sp > start => sp,
            _ => i,
        };

        rows.push(coalesce(&units[start..end]));

        // Drop the spaces that sit on the break.
        start = end;
        while start < units.len() && units[start].text == " " {
            start += 1;
        }
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(pairs: &[(&str, Role)]) -> Vec<RSpan> {
        pairs.iter().map(|(t, r)| RSpan::new(*t, *r)).collect()
    }

    fn texts(rows: &[Vec<RSpan>]) -> Vec<String> {
        rows.iter()
            .map(|r| r.iter().map(|s| s.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn a_short_run_stays_on_one_row() {
        let rows = wrap_spans(&spans(&[("hello", Role::Text)]), 20);
        assert_eq!(texts(&rows), vec!["hello"]);
    }

    #[test]
    fn it_breaks_at_a_space() {
        let rows = wrap_spans(&spans(&[("alpha bravo", Role::Text)]), 7);
        assert_eq!(texts(&rows), vec!["alpha", "bravo"]);
    }

    #[test]
    fn it_breaks_between_two_spans_with_no_space() {
        let rows = wrap_spans(
            &spans(&[("aaaa", Role::Strong), ("bbbb cccc", Role::Text)]),
            9,
        );
        assert_eq!(texts(&rows), vec!["aaaabbbb", "cccc"]);
    }

    #[test]
    fn a_break_keeps_the_role_of_each_piece() {
        let rows = wrap_spans(
            &spans(&[("aaaa", Role::Strong), ("bbbb cccc", Role::Text)]),
            9,
        );
        assert_eq!(rows[0][0].role, Role::Strong);
        assert_eq!(rows[0][0].text, "aaaa");
        assert_eq!(rows[0][1].role, Role::Text);
    }

    #[test]
    fn a_word_longer_than_the_width_is_split() {
        let rows = wrap_spans(&spans(&[("abcdefghij", Role::Text)]), 4);
        assert_eq!(texts(&rows), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn a_wide_grapheme_counts_as_two_cells() {
        // Four wide characters need eight cells, so a width of four fits two.
        let rows = wrap_spans(&spans(&[("日本語だ", Role::Text)]), 4);
        assert_eq!(texts(&rows), vec!["日本", "語だ"]);
    }

    #[test]
    fn a_joined_emoji_is_never_split() {
        let rows = wrap_spans(&spans(&[("👩‍💻👩‍💻", Role::Text)]), 2);
        // Each cluster is one grapheme, so each row holds exactly one.
        assert_eq!(texts(&rows), vec!["👩‍💻", "👩‍💻"]);
    }

    #[test]
    fn wrapping_never_loses_a_word() {
        let text = "alpha bravo charlie delta echo foxtrot golf";
        let rows = wrap_spans(&spans(&[(text, Role::Text)]), 11);
        let joined = texts(&rows).join(" ");
        assert_eq!(
            joined.split_whitespace().collect::<Vec<_>>(),
            text.split_whitespace().collect::<Vec<_>>()
        );
    }
}
