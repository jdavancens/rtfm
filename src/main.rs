use anyhow::{Context, Result};
use clap::Parser;
use crossterm::cursor;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use rtfm::app::App;
use rtfm::cli::Cli;
use rtfm::{render, ui, watch};
use std::io::{self, IsTerminal};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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
    let mut source = std::fs::read_to_string(&cli.file)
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

    // Keep the watcher alive for the whole run. Dropping it stops the watch.
    let _watcher = if cli.watch {
        let (wtx, wrx) = mpsc::channel::<()>();
        let tx = tx.clone();
        std::thread::spawn(move || {
            while wrx.recv().is_ok() {
                if tx.send(AppEvent::Changed).is_err() {
                    break;
                }
            }
        });
        match watch::watch(&cli.file, wtx) {
            Ok(w) => Some(w),
            Err(e) => {
                restore();
                return Err(anyhow::anyhow!("cannot watch {}: {e}", cli.file.display()));
            }
        }
    } else {
        None
    };

    let mut terminal = ratatui::init();
    let _guard = TerminalGuard;

    let name = cli.file.display().to_string();
    let mut app = App::new(0, 0);
    let mut doc = render::RenderedDoc::default();
    // Re-wrapping only matters when the width changes.
    let mut rendered_width = 0usize;
    let mut debounce = watch::Debounce::new(watch::WINDOW);
    let mut notice: Option<String> = None;

    loop {
        let size = terminal.size()?;
        app.viewport_h = size.height.saturating_sub(1) as usize;

        let width = cli.width.unwrap_or(size.width).max(1) as usize;
        if width != rendered_width {
            // Hold the reading position across the re-wrap.
            let anchor = doc.src_at_line(app.scroll);
            doc = render::render(&source, width);
            rendered_width = width;
            app.total_lines = doc.lines.len();
            if !doc.lines.is_empty() {
                app.scroll = doc.line_at_src(anchor);
            }
            app.clamp_scroll();
        }

        let status = match &notice {
            Some(msg) => format!(" {name}  {msg} "),
            None => format!(
                " {}  {}/{}{} ",
                name,
                (app.scroll + 1).min(app.total_lines.max(1)),
                app.total_lines,
                if cli.watch { "  [watching]" } else { "" }
            ),
        };
        terminal.draw(|f| ui::draw(f, &app, &doc, &status, color))?;

        // Wait for the next event, or wake to service a pending reload.
        let timeout = debounce.wait_for(Instant::now()).unwrap_or(IDLE_TICK);
        match rx.recv_timeout(timeout) {
            Ok(AppEvent::Term(ev)) => {
                notice = None;
                handle_term_event(&mut app, ev);
                // Drain the rest of the burst so a held key or a window drag
                // does not redraw once per event.
                while let Ok(next) = rx.try_recv() {
                    match next {
                        AppEvent::Term(ev) => handle_term_event(&mut app, ev),
                        AppEvent::Changed => debounce.note(Instant::now()),
                    }
                }
            }
            Ok(AppEvent::Changed) => debounce.note(Instant::now()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        if debounce.take_due(Instant::now()) {
            match watch::read_with_retry(&cli.file) {
                Ok(text) => {
                    source = text;
                    let anchor = doc.src_at_line(app.scroll);
                    doc = render::render(&source, rendered_width);
                    app.total_lines = doc.lines.len();
                    if !doc.lines.is_empty() {
                        app.scroll = doc.line_at_src(anchor);
                    }
                    app.clamp_scroll();
                    notice = None;
                }
                // A viewer must not exit because a file went away.
                Err(e) => notice = Some(format!("reload failed: {e}")),
            }
        }

        if app.quit {
            break;
        }
    }

    Ok(())
}

fn handle_term_event(app: &mut App, ev: Event) {
    match ev {
        // Windows reports press and release. Act on the press only.
        Event::Key(key) if key.kind == KeyEventKind::Press => app.handle_key(key),
        _ => {}
    }
}
