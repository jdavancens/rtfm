mod app;
mod cli;
mod ui;

use anyhow::{Context, Result};
use app::App;
use clap::Parser;
use cli::Cli;
use crossterm::cursor;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use std::io::{self, IsTerminal};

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

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Read the file before touching the terminal, so a bad path reports
    // normally instead of from inside the alternate screen.
    let source = std::fs::read_to_string(&cli.file)
        .with_context(|| format!("cannot read {}", cli.file.display()))?;

    let color = cli.color_enabled(std::env::var_os("NO_COLOR").is_some(), io::stdout().is_terminal());

    // Milestone 1 shows raw text. Milestone 2 replaces this with render().
    let lines: Vec<String> = source.lines().map(str::to_string).collect();

    // Install this hook first. `ratatui::init` then chains its own hook in
    // front, so the terminal is restored before this hook shows the cursor.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), cursor::Show);
        previous(info);
    }));

    let mut terminal = ratatui::init();
    let _guard = TerminalGuard;

    let name = cli.file.display().to_string();
    let mut app = App::new(lines.len(), 0);

    loop {
        let size = terminal.size()?;
        app.viewport_h = size.height.saturating_sub(1) as usize;

        let status = format!(
            " {}  {}/{} ",
            name,
            (app.scroll + 1).min(app.total_lines.max(1)),
            app.total_lines
        );
        terminal.draw(|f| ui::draw(f, &app, &lines, &status, color))?;

        match event::read()? {
            // Windows reports press and release. Act on the press only.
            Event::Key(key) if key.kind == KeyEventKind::Press => app.handle_key(key),
            _ => {}
        }

        if app.quit {
            break;
        }
    }

    Ok(())
}
