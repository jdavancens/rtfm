//! The only place in rtfm that names a color.
//!
//! Every style uses one of the 16 indexed ANSI colors and never sets a
//! background. The terminal owns those 16 slots, so rtfm inherits whatever
//! theme the user runs — Gruvbox, Solarized, Dracula — with no detection code
//! and no config file. `ansi_16_palette_only` enforces this.
//!
//! This module lives outside `render/` on purpose. `render/` must not depend
//! on `ratatui`, so the theme is applied at draw time instead.

use crate::render::Role;
use ratatui::style::{Color, Modifier, Style};

/// Indexed colors 0-15. The terminal maps these to the user's own palette.
const RED: Color = Color::Indexed(1);
const GREEN: Color = Color::Indexed(2);
const YELLOW: Color = Color::Indexed(3);
const BLUE: Color = Color::Indexed(4);
const MAGENTA: Color = Color::Indexed(5);
const CYAN: Color = Color::Indexed(6);
const DIM: Color = Color::Indexed(8);

pub fn style(role: Role) -> Style {
    let s = Style::new();
    match role {
        // Plain text takes no color at all, so the terminal foreground shows
        // through unchanged.
        Role::Text => s,
        Role::Emph => s.add_modifier(Modifier::ITALIC),
        Role::Strong => s.add_modifier(Modifier::BOLD),
        Role::Strike => s.add_modifier(Modifier::CROSSED_OUT),
        Role::Code => s.fg(YELLOW),
        // Dim comments recede; green strings stand out. Both read on any
        // palette, which is why these two are worth colouring and the rest of
        // a token stream is not.
        Role::CodeComment => s.fg(DIM),
        Role::CodeString => s.fg(GREEN),
        Role::Math => s.fg(GREEN),
        Role::Link => s.fg(BLUE).add_modifier(Modifier::UNDERLINED),
        Role::ListMarker => s.fg(CYAN),
        Role::Quote => s.fg(DIM),
        Role::Rule => s.fg(DIM),
        Role::TableRule => s.fg(DIM),
        // Cycle three hues so nesting depth reads at a glance.
        Role::Heading(1) => s.fg(MAGENTA).add_modifier(Modifier::BOLD),
        Role::Heading(2) => s.fg(CYAN).add_modifier(Modifier::BOLD),
        Role::Heading(3) => s.fg(GREEN).add_modifier(Modifier::BOLD),
        Role::Heading(4) => s.fg(YELLOW).add_modifier(Modifier::BOLD),
        Role::Heading(5) => s.fg(RED).add_modifier(Modifier::BOLD),
        Role::Heading(_) => s.fg(BLUE).add_modifier(Modifier::BOLD),
    }
}

/// The style for the link the cursor sits on.
///
/// Reverse video works on any palette, so focus needs no color of its own.
pub fn focused_link() -> Style {
    style(Role::Link).add_modifier(Modifier::REVERSED)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the core design decision. If this fails, rtfm has stopped
    /// matching the shell theme.
    #[test]
    fn ansi_16_palette_only() {
        for role in Role::ALL {
            let s = style(*role);
            assert!(s.bg.is_none(), "{role:?} sets a background");
            assert!(
                matches!(s.fg, None | Some(Color::Indexed(0..=15))),
                "{role:?} uses a non-indexed color: {:?}",
                s.fg
            );
        }
    }

    #[test]
    fn headings_are_bold() {
        for level in 1..=6u8 {
            assert!(
                style(Role::Heading(level))
                    .add_modifier
                    .contains(Modifier::BOLD),
                "heading {level} is not bold"
            );
        }
    }

    #[test]
    fn links_are_underlined() {
        assert!(
            style(Role::Link)
                .add_modifier
                .contains(Modifier::UNDERLINED)
        );
    }

    #[test]
    fn strong_is_bold_and_emphasis_is_italic() {
        assert!(style(Role::Strong).add_modifier.contains(Modifier::BOLD));
        assert!(style(Role::Emph).add_modifier.contains(Modifier::ITALIC));
    }

    #[test]
    fn strikethrough_is_crossed_out() {
        assert!(
            style(Role::Strike)
                .add_modifier
                .contains(Modifier::CROSSED_OUT)
        );
    }

    #[test]
    fn plain_text_takes_the_terminal_default() {
        assert_eq!(style(Role::Text).fg, None);
    }
}
