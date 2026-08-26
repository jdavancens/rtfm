use clap::Parser;
use std::path::PathBuf;

/// A persistent terminal markdown viewer.
#[derive(Parser, Debug)]
#[command(name = "rtfm", version, about)]
pub struct Cli {
    /// The markdown file to view.
    pub file: PathBuf,

    /// Deprecated. rtfm always watches the file on screen.
    #[arg(long, hide = true)]
    pub watch: bool,

    /// Wrap to this width instead of the terminal width.
    #[arg(long)]
    pub width: Option<u16>,

    /// Disable color output.
    #[arg(long)]
    pub no_color: bool,
}

impl Cli {
    /// Decide whether to emit color.
    ///
    /// The caller supplies the environment, so this stays pure and testable.
    pub fn color_enabled(&self, no_color_env: bool, stdout_is_tty: bool) -> bool {
        !self.no_color && !no_color_env && stdout_is_tty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).expect("args should parse")
    }

    #[test]
    fn no_color_env_var_disables_color() {
        let c = cli(&["rtfm", "a.md"]);
        assert!(!c.color_enabled(true, true));
    }

    #[test]
    fn piped_stdout_disables_color() {
        let c = cli(&["rtfm", "a.md"]);
        assert!(!c.color_enabled(false, false));
    }

    #[test]
    fn no_color_flag_disables_color() {
        let c = cli(&["rtfm", "a.md", "--no-color"]);
        assert!(!c.color_enabled(false, true));
    }

    #[test]
    fn color_is_on_for_a_plain_tty_run() {
        let c = cli(&["rtfm", "a.md"]);
        assert!(c.color_enabled(false, true));
    }
}
