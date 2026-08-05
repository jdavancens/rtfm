use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The viewer state that does not depend on a terminal.
#[derive(Debug)]
pub struct App {
    /// Index of the first visible line.
    pub scroll: usize,
    /// Number of lines in the rendered document.
    pub total_lines: usize,
    /// Number of lines the viewport can show.
    pub viewport_h: usize,
    /// Set when the user asks to quit.
    pub quit: bool,
    /// Set after a lone `g`, so the next `g` completes the `gg` command.
    pending_g: bool,
}

impl App {
    pub fn new(total_lines: usize, viewport_h: usize) -> Self {
        Self {
            scroll: 0,
            total_lines,
            viewport_h,
            quit: false,
            pending_g: false,
        }
    }

    /// Map a key to a state change.
    ///
    /// This takes no terminal, so the whole key map is testable.
    pub fn handle_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let half = (self.viewport_h / 2).max(1);
        let page = self.viewport_h.max(1);

        // `gg` needs the previous key. Clear the flag here, so every branch
        // except `g` itself ends the pending state.
        let after_g = self.pending_g;
        self.pending_g = false;

        match key.code {
            KeyCode::Char('q') if !ctrl => self.quit = true,
            KeyCode::Char('j') | KeyCode::Down if !ctrl => self.scroll_down(1),
            KeyCode::Char('k') | KeyCode::Up if !ctrl => self.scroll_up(1),
            KeyCode::Char('d') if ctrl => self.scroll_down(half),
            KeyCode::Char('u') if ctrl => self.scroll_up(half),
            KeyCode::Char('f') if ctrl => self.scroll_down(page),
            KeyCode::Char('b') if ctrl => self.scroll_up(page),
            KeyCode::PageDown => self.scroll_down(page),
            KeyCode::PageUp => self.scroll_up(page),
            KeyCode::Char('G') => self.scroll = self.max_scroll(),
            KeyCode::Char('g') if after_g => self.scroll = 0,
            KeyCode::Char('g') => self.pending_g = true,
            _ => {}
        }
    }

    /// The largest valid scroll offset.
    ///
    /// The last page must stay full, so this stops one viewport from the end.
    pub fn max_scroll(&self) -> usize {
        self.total_lines.saturating_sub(self.viewport_h)
    }

    pub fn scroll_down(&mut self, n: usize) {
        self.scroll = self.scroll.saturating_add(n).min(self.max_scroll());
    }

    pub fn scroll_up(&mut self, n: usize) {
        self.scroll = self.scroll.saturating_sub(n);
    }

    /// Pull the scroll back inside the document.
    ///
    /// A re-wrap or a reload changes the line count, so the offset held from
    /// before can point past the end.
    pub fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.min(self.max_scroll());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn scroll_down_stops_at_the_last_page() {
        let mut app = App::new(100, 10);
        app.scroll_down(500);
        assert_eq!(app.scroll, 90);
    }

    #[test]
    fn scroll_up_stops_at_the_top() {
        let mut app = App::new(100, 10);
        app.scroll_up(5);
        assert_eq!(app.scroll, 0);
    }

    #[test]
    fn clamp_pulls_the_scroll_back_when_the_document_shrinks() {
        let mut app = App::new(100, 10);
        app.handle_key(key('G'));
        assert_eq!(app.scroll, 90);

        app.total_lines = 20;
        app.clamp_scroll();
        assert_eq!(app.scroll, 10);
    }

    #[test]
    fn clamp_leaves_a_valid_scroll_alone() {
        let mut app = App::new(100, 10);
        app.scroll = 5;
        app.clamp_scroll();
        assert_eq!(app.scroll, 5);
    }

    #[test]
    fn a_document_shorter_than_the_viewport_cannot_scroll() {
        let app = App::new(3, 40);
        assert_eq!(app.max_scroll(), 0);
    }

    #[test]
    fn q_quits() {
        let mut app = App::new(100, 10);
        app.handle_key(key('q'));
        assert!(app.quit);
    }

    #[test]
    fn j_and_k_move_one_line() {
        let mut app = App::new(100, 10);
        app.handle_key(key('j'));
        assert_eq!(app.scroll, 1);
        app.handle_key(key('k'));
        assert_eq!(app.scroll, 0);
    }

    #[test]
    fn shift_g_jumps_to_the_end() {
        let mut app = App::new(100, 10);
        app.handle_key(key('G'));
        assert_eq!(app.scroll, 90);
    }

    #[test]
    fn gg_jumps_to_the_top() {
        let mut app = App::new(100, 10);
        app.handle_key(key('G'));
        app.handle_key(key('g'));
        app.handle_key(key('g'));
        assert_eq!(app.scroll, 0);
    }

    #[test]
    fn a_lone_g_does_not_move() {
        let mut app = App::new(100, 10);
        app.handle_key(key('G'));
        app.handle_key(key('g'));
        assert_eq!(app.scroll, 90);
    }

    #[test]
    fn ctrl_d_moves_half_a_viewport() {
        let mut app = App::new(100, 10);
        app.handle_key(ctrl('d'));
        assert_eq!(app.scroll, 5);
    }

    #[test]
    fn ctrl_f_moves_a_full_viewport() {
        let mut app = App::new(100, 10);
        app.handle_key(ctrl('f'));
        assert_eq!(app.scroll, 10);
    }
}
