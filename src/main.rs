use anyhow::{Context, Result};
use clap::Parser;
use crossterm::cursor;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use rtfm::app::resolve::{self, LinkTarget};
use rtfm::app::{Action, App, Visit};
use rtfm::cli::Cli;
use rtfm::{render, ui, watch};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The document on screen.
struct Open {
    path: PathBuf,
    source: String,
    doc: render::RenderedDoc,
}

impl Open {
    /// The directory links in this document resolve against.
    fn base_dir(&self) -> PathBuf {
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// Undo every terminal change this program made.
///
/// `ratatui::restore` disables raw mode and leaves the alternate screen, but it
/// does not show the cursor. `Terminal::draw` hides the cursor on every frame,
/// so the cursor must be restored here. Otherwise the shell is left with an
/// invisible cursor after rtfm exits.
fn restore() {
    ratatui::restore();
    let _ = execute!(io::stdout(), cursor::Show);
}

/// Restores the terminal when the run ends, including on an early error return.
struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}

/// What the event loop reacts to.
enum AppEvent {
    Term(Event),
    /// The watched file changed.
    Changed,
}

/// How long to block when nothing is pending.
const IDLE_TICK: Duration = Duration::from_millis(250);

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Read the file before touching the terminal, so a bad path reports
    // normally instead of from inside the alternate screen.
    let source = std::fs::read_to_string(&cli.file)
        .with_context(|| format!("cannot read {}", cli.file.display()))?;

    let color = cli.color_enabled(
        std::env::var_os("NO_COLOR").is_some(),
        io::stdout().is_terminal(),
    );

    // Install this hook first. `ratatui::init` then chains its own hook in
    // front, so the terminal is restored before this hook shows the cursor.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), cursor::Show);
        previous(info);
    }));

    let (tx, rx) = mpsc::channel::<AppEvent>();

    // Terminal input runs on its own thread and feeds the same channel as the
    // file watcher, so the loop waits on one place.
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            // Stop when the terminal closes or the main loop hangs up.
            while let Ok(ev) = event::read() {
                if tx.send(AppEvent::Term(ev)).is_err() {
                    break;
                }
            }
        });
    }

    // The watcher reports on one file at a time, so it is re-created whenever
    // the reader jumps. `wtx` is kept alive to clone for each new watch.
    let (wtx, wrx) = mpsc::channel::<()>();
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            while wrx.recv().is_ok() {
                if tx.send(AppEvent::Changed).is_err() {
                    break;
                }
            }
        });
    }

    let mut terminal = ratatui::init();
    let _guard = TerminalGuard;

    let mut app = App::new(0, 0);
    let mut open = Open {
        path: cli.file.clone(),
        source,
        doc: render::RenderedDoc::default(),
    };
    // Re-wrapping only matters when the width changes.
    let mut rendered_width = 0usize;
    let mut debounce = watch::Debounce::new(watch::WINDOW);
    // Matches are recomputed only when the query actually changes.
    let mut last_query: Option<String> = None;
    // The live watch and the path it reports on. Dropping the watch stops it.
    let mut watcher: Option<watch::Handle> = None;
    let mut watched = PathBuf::new();
    retarget(
        &mut app,
        &mut watcher,
        &mut watched,
        &mut debounce,
        &cli.file,
        &wtx,
    );

    loop {
        let size = terminal.size()?;
        app.viewport_h = size.height.saturating_sub(1) as usize;

        let width = cli.width.unwrap_or(size.width).max(1) as usize;
        if width != rendered_width {
            // Hold the reading position across the re-wrap.
            let anchor = open.doc.src_at_line(app.scroll);
            open.doc = render::render(&open.source, width);
            rendered_width = width;
            sync_doc(&mut app, &open.doc, Some(anchor));
        }

        let name = open
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| open.path.display().to_string());

        let status = match &app.notice {
            Some(msg) => format!(" {name}  {msg} "),
            None => format!(
                " {}  {}/{}{} ",
                name,
                (app.scroll + 1).min(app.total_lines.max(1)),
                app.total_lines,
                if app.history.is_empty() {
                    String::new()
                } else {
                    format!("  ←{}", app.history.len())
                },
            ),
        };
        terminal.draw(|f| ui::draw(f, &app, &open.doc, &status, color))?;

        // Wait for the next event, or wake to service a pending reload.
        let timeout = debounce.wait_for(Instant::now()).unwrap_or(IDLE_TICK);
        match rx.recv_timeout(timeout) {
            Ok(AppEvent::Term(ev)) => {
                handle_term_event(&mut app, ev);
                // Drain the rest of the burst so a held key or a window drag
                // does not redraw once per event.
                while let Ok(next) = rx.try_recv() {
                    match next {
                        AppEvent::Term(ev) => handle_term_event(&mut app, ev),
                        AppEvent::Changed => debounce.note(Instant::now()),
                    }
                }
                app.scroll_to_focus(|id| open.doc.line_of(id));

                // Recompute matches when the query changes, then land on the
                // first match at or below where the reader already is.
                if app.query.as_deref() != last_query.as_deref() {
                    last_query = app.query.clone();
                    app.matches = match app.query.as_deref() {
                        Some(q) => open.doc.find(q),
                        None => Vec::new(),
                    };
                    if app.query.is_some() {
                        if app.matches.is_empty() {
                            app.notice = Some("no matches".into());
                        } else {
                            app.select_first_match();
                        }
                    }
                }
            }
            Ok(AppEvent::Changed) => debounce.note(Instant::now()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if let Some(action) = app.pending.take() {
            navigate(&mut app, &mut open, action, rendered_width);
            // The watch follows the reader, so the file on screen stays live.
            if open.path != watched {
                let path = open.path.clone();
                retarget(
                    &mut app,
                    &mut watcher,
                    &mut watched,
                    &mut debounce,
                    &path,
                    &wtx,
                );
            }
        }

        if debounce.take_due(Instant::now()) {
            match watch::read_with_retry(&open.path) {
                Ok(text) => {
                    open.source = text;
                    let anchor = open.doc.src_at_line(app.scroll);
                    open.doc = render::render(&open.source, rendered_width);
                    sync_doc(&mut app, &open.doc, Some(anchor));
                }
                // A viewer must not exit because a file went away.
                Err(e) => app.notice = Some(format!("reload failed: {e}")),
            }
        }

        if app.quit {
            break;
        }
    }

    Ok(())
}

/// Point the watch at `path`, dropping the previous watch.
///
/// A viewer must not exit because a watch could not start, so a failure only
/// sets a notice.
fn retarget(
    app: &mut App,
    watcher: &mut Option<watch::Handle>,
    watched: &mut PathBuf,
    debounce: &mut watch::Debounce,
    path: &Path,
    tx: &mpsc::Sender<()>,
) {
    // Drop the old watch first, so only one directory is watched at a time.
    *watcher = None;
    // A pending event belongs to the previous file. Discard it.
    *debounce = watch::Debounce::new(watch::WINDOW);
    match watch::watch(path, tx.clone()) {
        Ok(w) => *watcher = Some(w),
        Err(e) => app.notice = Some(format!("cannot watch {}: {e}", path.display())),
    }
    *watched = path.to_path_buf();
}

/// Point the app at a freshly rendered document.
fn sync_doc(app: &mut App, doc: &render::RenderedDoc, anchor: Option<usize>) {
    app.total_lines = doc.lines.len();
    app.link_count = doc.links.len();
    app.focused = None;
    // Line numbers move when the document is re-rendered, so old match
    // positions would point at the wrong text.
    app.matches = match app.query.as_deref() {
        Some(q) => doc.find(q),
        None => Vec::new(),
    };
    app.match_idx = 0;
    if let Some(a) = anchor
        && !doc.lines.is_empty()
    {
        app.scroll = doc.line_at_src(a);
    }
    app.clamp_scroll();
}

/// Follow a link or return to the previous document.
///
/// A failure here only sets a notice. A viewer must never exit because a link
/// pointed somewhere unhelpful.
fn navigate(app: &mut App, open: &mut Open, action: Action, width: usize) {
    match action {
        Action::Follow(id) => {
            let Some(link) = open.doc.links.get(id.0 as usize) else {
                return;
            };
            match resolve::resolve(&link.dest, &open.base_dir()) {
                LinkTarget::External(url) => {
                    // rtfm shows the address rather than launching a browser.
                    // A viewer should not have outward-facing side effects.
                    app.notice = Some(format!("external: {url}"));
                }
                LinkTarget::Anchor(slug) => match open.doc.anchors.get(&slug) {
                    Some(&line) => {
                        app.scroll = line;
                        app.clamp_scroll();
                    }
                    None => app.notice = Some(format!("no heading '{slug}'")),
                },
                LinkTarget::LocalFile { path, anchor } => {
                    if path.is_dir() {
                        app.notice = Some(format!("{} is a directory", path.display()));
                        return;
                    }
                    match std::fs::read_to_string(&path) {
                        Ok(text) => {
                            app.history.push(Visit {
                                path: open.path.clone(),
                                anchor: open.doc.src_at_line(app.scroll),
                            });
                            open.path = path;
                            open.source = text;
                            open.doc = render::render(&open.source, width);
                            app.scroll = 0;
                            sync_doc(app, &open.doc, None);

                            if let Some(slug) = anchor {
                                match open.doc.anchors.get(&slug) {
                                    Some(&line) => app.scroll = line,
                                    None => {
                                        app.notice = Some(format!("no heading '{slug}'"));
                                    }
                                }
                                app.clamp_scroll();
                            }
                        }
                        Err(e) => {
                            app.notice = Some(format!("{}: {e}", path.display()));
                        }
                    }
                }
            }
        }
        Action::Back => {
            let Some(previous) = app.history.pop() else {
                return;
            };
            match std::fs::read_to_string(&previous.path) {
                Ok(text) => {
                    open.path = previous.path;
                    open.source = text;
                    open.doc = render::render(&open.source, width);
                    sync_doc(app, &open.doc, Some(previous.anchor));
                }
                Err(e) => app.notice = Some(format!("cannot go back: {e}")),
            }
        }
    }
}

fn handle_term_event(app: &mut App, ev: Event) {
    match ev {
        // Windows reports press and release. Act on the press only.
        Event::Key(key) if key.kind == KeyEventKind::Press => app.handle_key(key),
        _ => {}
    }
}
