use crate::app::App;
use crate::render::{RLine, RenderedDoc};
use crate::theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

/// Convert one rendered line into a styled `ratatui` line.
///
/// This is where the theme is applied. Keeping it out of `render/` means
/// snapshots stay free of styling and `--no-color` costs one branch.
fn to_line(line: &RLine, color: bool) -> Line<'static> {
    let spans: Vec<Span<'static>> = line
        .spans
        .iter()
        .map(|s| {
            let style = if color {
                theme::style(s.role)
            } else {
                Style::default()
            };
            Span::styled(s.text.clone(), style)
        })
        .collect();
    Line::from(spans)
}

/// Draw the document and the status bar.
///
/// The bottom row holds the status bar. Everything above it shows the slice of
/// the document that starts at the scroll offset. Lines are never wrapped
/// here, because `render/` already wrapped them to the target width.
pub fn draw(frame: &mut Frame, app: &App, doc: &RenderedDoc, status: &str, color: bool) {
    let area = frame.area();
    if area.height == 0 {
        return;
    }

    let body_h = area.height.saturating_sub(1);
    let body = Rect::new(area.x, area.y, area.width, body_h);
    let status_area = Rect::new(area.x, area.y + body_h, area.width, 1);

    let visible: Vec<Line> = doc
        .lines
        .iter()
        .skip(app.scroll)
        .take(body_h as usize)
        .map(|l| to_line(l, color))
        .collect();

    frame.render_widget(Paragraph::new(visible), body);

    // Reverse video is the one style that works on any palette, so the status
    // bar needs no color of its own.
    let status_style = if color {
        Style::new().add_modifier(Modifier::REVERSED)
    } else {
        Style::new()
    };
    frame.render_widget(
        Paragraph::new(Line::raw(status)).style(status_style),
        status_area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::Color;

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn render_md(md: &str, app: &App, w: u16, h: u16, color: bool) -> Buffer {
        let doc = render::render(md, w as usize);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).expect("terminal");
        terminal
            .draw(|f| draw(f, app, &doc, "status", color))
            .expect("draw");
        terminal.backend().buffer().clone()
    }

    fn numbered_doc(n: usize) -> RenderedDoc {
        let md: String = (0..n).map(|i| format!("line {i}\n\n")).collect();
        render::render(&md, 80)
    }

    fn render_doc(doc: &RenderedDoc, app: &App, w: u16, h: u16, color: bool) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).expect("terminal");
        terminal
            .draw(|f| draw(f, app, doc, "status", color))
            .expect("draw");
        terminal.backend().buffer().clone()
    }

    #[test]
    fn the_top_row_shows_the_line_at_the_scroll_offset() {
        let doc = numbered_doc(50);
        let mut app = App::new(doc.lines.len(), 5);
        // Blank lines separate the paragraphs, so line 10 is "line 5".
        app.scroll = 10;
        let buf = render_doc(&doc, &app, 20, 6, false);
        assert_eq!(row_text(&buf, 0), "line 5");
    }

    #[test]
    fn the_status_bar_sits_on_the_bottom_row() {
        let doc = numbered_doc(50);
        let app = App::new(doc.lines.len(), 5);
        let buf = render_doc(&doc, &app, 20, 6, false);
        assert_eq!(row_text(&buf, 5), "status");
    }

    #[test]
    fn a_heading_is_bold_when_color_is_on() {
        let buf = render_md("# Title\n", &App::new(1, 5), 20, 6, true);
        let cell = buf.cell((0, 0)).unwrap();
        assert!(cell.modifier.contains(Modifier::BOLD), "heading not bold");
        assert_eq!(cell.fg, Color::Indexed(5));
    }

    #[test]
    fn no_color_leaves_every_cell_unstyled() {
        let buf = render_md("# Title\n", &App::new(1, 5), 20, 6, false);
        let cell = buf.cell((0, 0)).unwrap();
        assert!(!cell.modifier.contains(Modifier::BOLD));
        assert_eq!(cell.fg, Color::Reset);
    }

    #[test]
    fn a_long_code_line_is_clipped_not_wrapped() {
        // The code block is wider than the viewport. It must occupy one row.
        let md = "```\nabcdefghijklmnopqrstuvwxyz\n```\n";
        let buf = render_md(md, &App::new(1, 5), 10, 6, false);
        assert_eq!(row_text(&buf, 0), "abcdefghij");
        assert_eq!(row_text(&buf, 1), "");
    }
}
