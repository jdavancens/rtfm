use crate::app::App;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

/// Draw the document and the status bar.
///
/// The bottom row holds the status bar. Everything above it shows the slice of
/// `lines` that starts at the scroll offset.
pub fn draw(frame: &mut Frame, app: &App, lines: &[String], status: &str, color: bool) {
    let area = frame.area();
    if area.height == 0 {
        return;
    }

    let body_h = area.height.saturating_sub(1);
    let body = Rect::new(area.x, area.y, area.width, body_h);
    let status_area = Rect::new(area.x, area.y + body_h, area.width, 1);

    let visible: Vec<Line> = lines
        .iter()
        .skip(app.scroll)
        .take(body_h as usize)
        .map(|s| Line::raw(s.as_str()))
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
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::style::Modifier;

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .filter_map(|x| buf.cell((x, y)).map(|c| c.symbol().to_string()))
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn render_with_color(app: &App, lines: &[String], w: u16, h: u16, color: bool) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).expect("terminal");
        terminal
            .draw(|f| draw(f, app, lines, "status", color))
            .expect("draw");
        terminal.backend().buffer().clone()
    }

    fn render(app: &App, lines: &[String], w: u16, h: u16) -> Buffer {
        render_with_color(app, lines, w, h, false)
    }

    fn numbered(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("line {i}")).collect()
    }

    #[test]
    fn the_top_row_shows_the_line_at_the_scroll_offset() {
        let lines = numbered(100);
        let mut app = App::new(100, 5);
        app.scroll = 10;
        let buf = render(&app, &lines, 20, 6);
        assert_eq!(row_text(&buf, 0), "line 10");
    }

    #[test]
    fn the_status_bar_sits_on_the_bottom_row() {
        let lines = numbered(100);
        let app = App::new(100, 5);
        let buf = render(&app, &lines, 20, 6);
        assert_eq!(row_text(&buf, 5), "status");
    }

    #[test]
    fn the_last_page_does_not_repeat_lines_past_the_end() {
        let lines = numbered(7);
        let mut app = App::new(7, 5);
        app.scroll = app.max_scroll();
        let buf = render(&app, &lines, 20, 6);
        assert_eq!(row_text(&buf, 0), "line 2");
        assert_eq!(row_text(&buf, 4), "line 6");
    }

    #[test]
    fn the_status_bar_is_reversed_only_when_color_is_on() {
        let lines = numbered(10);
        let app = App::new(10, 5);

        let plain = render_with_color(&app, &lines, 20, 6, false);
        assert!(!plain.cell((0, 5)).unwrap().modifier.contains(Modifier::REVERSED));

        let colored = render_with_color(&app, &lines, 20, 6, true);
        assert!(
            colored
                .cell((0, 5))
                .unwrap()
                .modifier
                .contains(Modifier::REVERSED)
        );
    }
}
