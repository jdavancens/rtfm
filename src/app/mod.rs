pub mod resolve;

use crate::render::LinkId;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::PathBuf;

/// Where the reader was, so going back returns them there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    pub path: PathBuf,
    /// Scroll position as a source byte offset, not a line number.
    pub anchor: usize,
}

/// An action the event loop must carry out, because it needs the filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Follow(LinkId),
    Back,
}

/// Whether keys move the view or type into the search prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Normal,
    /// Typing a query. Holds what has been typed so far.
    Search(String),
}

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
    /// How many links the current document has.
    pub link_count: usize,
    /// Which link the cursor sits on.
    pub focused: Option<LinkId>,
    /// Documents visited before this one.
    pub history: Vec<Visit>,
    /// Requested by the last key, for the event loop to perform.
    pub pending: Option<Action>,
    /// Shown in the status bar until the next key.
    pub notice: Option<String>,
    /// Whether keys scroll or type into the search prompt.
    pub mode: Mode,
    /// The committed query, kept so matches stay highlighted.
    pub query: Option<String>,
    /// Line indices that match the query.
    pub matches: Vec<usize>,
    /// Which match `n` and `N` step from.
    pub match_idx: usize,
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
            link_count: 0,
            focused: None,
            history: Vec::new(),
            pending: None,
            notice: None,
            mode: Mode::Normal,
            query: None,
            matches: Vec::new(),
            match_idx: 0,
            pending_g: false,
        }
    }

    /// Move the cursor to the next link, wrapping at the end.
    pub fn focus_next(&mut self) {
        if self.link_count == 0 {
            self.focused = None;
            return;
        }
        self.focused = Some(match self.focused {
            Some(LinkId(i)) => LinkId(((i as usize + 1) % self.link_count) as u32),
            None => LinkId(0),
        });
    }

    /// Move the cursor to the previous link, wrapping at the start.
    pub fn focus_prev(&mut self) {
        if self.link_count == 0 {
            self.focused = None;
            return;
        }
        self.focused = Some(match self.focused {
            Some(LinkId(0)) => LinkId((self.link_count - 1) as u32),
            Some(LinkId(i)) => LinkId(i - 1),
            None => LinkId((self.link_count - 1) as u32),
        });
    }

    /// Move to the next or previous match and scroll it into view.
    pub fn step_match(&mut self, delta: isize) {
        if self.matches.is_empty() {
            self.notice = Some("no matches".into());
            return;
        }
        let n = self.matches.len() as isize;
        self.match_idx = (((self.match_idx as isize + delta) % n + n) % n) as usize;
        self.reveal(self.matches[self.match_idx]);
    }

    /// Select the match at or after the current scroll position.
    ///
    /// After a new search the reader expects to land on the next match below
    /// them, not back at the top of the document.
    pub fn select_first_match(&mut self) {
        self.match_idx = self
            .matches
            .iter()
            .position(|&l| l >= self.scroll)
            .unwrap_or(0);
        if let Some(&line) = self.matches.get(self.match_idx) {
            self.reveal(line);
        }
    }

    /// Scroll so that `line` is on screen.
    pub fn reveal(&mut self, line: usize) {
        if line < self.scroll {
            self.scroll = line;
        } else if line >= self.scroll + self.viewport_h {
            self.scroll = line.saturating_sub(self.viewport_h.saturating_sub(1));
        }
        self.clamp_scroll();
    }

    /// Bring the focused link into view.
    ///
    /// `line_of` reports which line holds a link, so this stays free of the
    /// document type.
    pub fn scroll_to_focus(&mut self, line_of: impl Fn(LinkId) -> Option<usize>) {
        let Some(id) = self.focused else { return };
        let Some(line) = line_of(id) else { return };

        if line < self.scroll {
            self.scroll = line;
        } else if line >= self.scroll + self.viewport_h {
            // Put the link on the last visible row.
            self.scroll = line.saturating_sub(self.viewport_h.saturating_sub(1));
        }
        self.clamp_scroll();
    }

    /// Map a key to a state change.
    ///
    /// This takes no terminal, so the whole key map is testable.
    pub fn handle_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let half = (self.viewport_h / 2).max(1);
        let page = self.viewport_h.max(1);

        if let Mode::Search(input) = &mut self.mode {
            match key.code {
                KeyCode::Esc => self.mode = Mode::Normal,
                KeyCode::Enter => {
                    let q = std::mem::take(input);
                    self.mode = Mode::Normal;
                    self.query = if q.is_empty() { None } else { Some(q) };
                }
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char(c) => input.push(c),
                _ => {}
            }
            return;
        }

        // `gg` needs the previous key. Clear the flag here, so every branch
        // except `g` itself ends the pending state.
        let after_g = self.pending_g;
        self.pending_g = false;
        self.notice = None;

        match key.code {
            KeyCode::Tab => self.focus_next(),
            KeyCode::BackTab => self.focus_prev(),
            KeyCode::Enter => {
                if let Some(id) = self.focused {
                    self.pending = Some(Action::Follow(id));
                }
            }
            KeyCode::Char('o') if ctrl => {
                if !self.history.is_empty() {
                    self.pending = Some(Action::Back);
                }
            }
            KeyCode::Char('q') if !ctrl => self.quit = true,
            KeyCode::Char('j') | KeyCode::Down if !ctrl => self.scroll_down(1),
            KeyCode::Char('k') | KeyCode::Up if !ctrl => self.scroll_up(1),
            KeyCode::Char('d') if ctrl => self.scroll_down(half),
            KeyCode::Char('u') if ctrl => self.scroll_up(half),
            KeyCode::Char('f') if ctrl => self.scroll_down(page),
            KeyCode::Char('b') if ctrl => self.scroll_up(page),
            KeyCode::PageDown => self.scroll_down(page),
            KeyCode::PageUp => self.scroll_up(page),
            KeyCode::Char('/') => self.mode = Mode::Search(String::new()),
            KeyCode::Char('n') if !ctrl => self.step_match(1),
            KeyCode::Char('N') => self.step_match(-1),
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

    fn linked(count: usize) -> App {
        let mut app = App::new(100, 10);
        app.link_count = count;
        app
    }

    fn tab() -> KeyEvent {
        KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
    }

    fn back_tab() -> KeyEvent {
        KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)
    }

    #[test]
    fn tab_focuses_the_first_link() {
        let mut app = linked(3);
        app.handle_key(tab());
        assert_eq!(app.focused, Some(LinkId(0)));
    }

    #[test]
    fn tab_walks_the_links_in_document_order() {
        let mut app = linked(3);
        for expected in [0, 1, 2] {
            app.handle_key(tab());
            assert_eq!(app.focused, Some(LinkId(expected)));
        }
    }

    #[test]
    fn tab_wraps_at_the_last_link() {
        let mut app = linked(2);
        app.handle_key(tab());
        app.handle_key(tab());
        app.handle_key(tab());
        assert_eq!(app.focused, Some(LinkId(0)));
    }

    #[test]
    fn shift_tab_walks_backwards_and_wraps() {
        let mut app = linked(3);
        app.handle_key(back_tab());
        assert_eq!(app.focused, Some(LinkId(2)));
        app.handle_key(back_tab());
        assert_eq!(app.focused, Some(LinkId(1)));
    }

    #[test]
    fn a_document_with_no_links_cannot_focus() {
        let mut app = linked(0);
        app.handle_key(tab());
        assert_eq!(app.focused, None);
    }

    #[test]
    fn enter_requests_following_the_focused_link() {
        let mut app = linked(2);
        app.handle_key(tab());
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.pending, Some(Action::Follow(LinkId(0))));
    }

    #[test]
    fn enter_with_no_focused_link_does_nothing() {
        let mut app = linked(2);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.pending, None);
    }

    #[test]
    fn ctrl_o_requests_going_back() {
        let mut app = linked(0);
        app.history.push(Visit {
            path: PathBuf::from("/a.md"),
            anchor: 0,
        });
        app.handle_key(ctrl('o'));
        assert_eq!(app.pending, Some(Action::Back));
    }

    #[test]
    fn going_back_with_no_history_does_nothing() {
        let mut app = linked(0);
        app.handle_key(ctrl('o'));
        assert_eq!(app.pending, None);
    }

    #[test]
    fn focusing_scrolls_the_link_into_view() {
        let mut app = linked(2);
        app.handle_key(tab());
        // Pretend the first link sits far down the document.
        app.scroll_to_focus(|_| Some(60));
        assert!(
            app.scroll <= 60 && 60 < app.scroll + app.viewport_h,
            "link at line 60 not visible with scroll {}",
            app.scroll
        );
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            app.handle_key(key(c));
        }
    }

    fn enter() -> KeyEvent {
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
    }

    #[test]
    fn slash_starts_a_search() {
        let mut app = linked(0);
        app.handle_key(key('/'));
        assert_eq!(app.mode, Mode::Search(String::new()));
    }

    #[test]
    fn typing_builds_the_query() {
        let mut app = linked(0);
        app.handle_key(key('/'));
        typed(&mut app, "abc");
        assert_eq!(app.mode, Mode::Search("abc".into()));
    }

    #[test]
    fn search_keys_do_not_scroll_the_document() {
        // `j` is a movement key in normal mode but a character while typing.
        let mut app = linked(0);
        app.handle_key(key('/'));
        typed(&mut app, "jjj");
        assert_eq!(app.scroll, 0);
        assert_eq!(app.mode, Mode::Search("jjj".into()));
    }

    #[test]
    fn backspace_edits_the_query() {
        let mut app = linked(0);
        app.handle_key(key('/'));
        typed(&mut app, "abc");
        app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.mode, Mode::Search("ab".into()));
    }

    #[test]
    fn enter_commits_the_query() {
        let mut app = linked(0);
        app.handle_key(key('/'));
        typed(&mut app, "find me");
        app.handle_key(enter());
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.query.as_deref(), Some("find me"));
    }

    #[test]
    fn escape_abandons_the_search() {
        let mut app = linked(0);
        app.handle_key(key('/'));
        typed(&mut app, "abc");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.query, None);
    }

    #[test]
    fn an_empty_query_clears_the_search() {
        let mut app = linked(0);
        app.query = Some("old".into());
        app.handle_key(key('/'));
        app.handle_key(enter());
        assert_eq!(app.query, None);
    }

    #[test]
    fn n_steps_forward_through_matches() {
        let mut app = linked(0);
        app.matches = vec![5, 40, 70];
        app.select_first_match();
        assert_eq!(app.match_idx, 0);
        app.handle_key(key('n'));
        assert_eq!(app.match_idx, 1);
    }

    #[test]
    fn n_wraps_at_the_last_match() {
        let mut app = linked(0);
        app.matches = vec![5, 40];
        app.handle_key(key('n'));
        app.handle_key(key('n'));
        assert_eq!(app.match_idx, 0);
    }

    #[test]
    fn shift_n_steps_backwards_and_wraps() {
        let mut app = linked(0);
        app.matches = vec![5, 40, 70];
        app.handle_key(key('N'));
        assert_eq!(app.match_idx, 2);
    }

    #[test]
    fn stepping_scrolls_the_match_into_view() {
        let mut app = linked(0);
        app.matches = vec![80];
        app.handle_key(key('n'));
        assert!(
            app.scroll <= 80 && 80 < app.scroll + app.viewport_h,
            "match at line 80 not visible with scroll {}",
            app.scroll
        );
    }

    #[test]
    fn searching_with_no_matches_reports_rather_than_moving() {
        let mut app = linked(0);
        app.handle_key(key('n'));
        assert_eq!(app.scroll, 0);
        assert_eq!(app.notice.as_deref(), Some("no matches"));
    }

    #[test]
    fn a_new_search_starts_from_the_current_position() {
        // The reader expects the next match below them, not the first in the
        // document.
        let mut app = linked(0);
        app.scroll = 50;
        app.matches = vec![5, 60, 70];
        app.select_first_match();
        assert_eq!(app.match_idx, 1);
    }

    #[test]
    fn focusing_a_visible_link_does_not_scroll() {
        let mut app = linked(2);
        app.scroll = 20;
        app.handle_key(tab());
        app.scroll_to_focus(|_| Some(25));
        assert_eq!(app.scroll, 20);
    }
}
