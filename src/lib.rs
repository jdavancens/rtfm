//! rtfm — a persistent terminal markdown viewer.
//!
//! The crate is split so that `render` stays pure. It performs no file access
//! and no terminal access, and it does not depend on `ratatui`. Everything
//! that touches the outside world lives in `ui` and the binary.

pub mod app;
pub mod cli;
pub mod render;
pub mod theme;
pub mod ui;
pub mod watch;
