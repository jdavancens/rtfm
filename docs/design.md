# rtfm — design

Date: 2026-08-04

## Problem

Reading markdown in a terminal today means one of two bad options. `cat` shows
raw syntax. A renderer like `glow` prints once and exits, so you lose the
document when you scroll. Neither renders LaTeX or mermaid.

`rtfm` opens a markdown file in a persistent, keyboard-driven window. It stays
open, like vim.

## Requirements

1. Keep a window open and accept keyboard commands.
2. Render LaTeX math.
3. Render mermaid diagrams as text art.
4. Color the output to match the theme of the shell.
5. Re-render on file change, always, for the file on screen.

## Decisions

| Topic | Decision |
|---|---|
| Language | Rust |
| Scope | One file. Local `.md` links open in the window. A back-stack holds history. No file tree. |
| Color | The 16 indexed ANSI colors only. Never set a background color. |
| LaTeX | Substitute Unicode on one line. No 2D layout for display math. |
| Mermaid | Use the `mermaid-text` crate. It renders flowcharts only. |
| Watch | Re-render on change and keep the scroll position. Always on. |

### Why 16 colors

The terminal owns its palette. If `rtfm` uses indexed colors 0 to 15, the
terminal substitutes the user's own theme. Gruvbox, Solarized, and Dracula
then work with no detection code and no config file.

This is the one rule that delivers requirement 4. `theme.rs` is the only file
that names a color, and one test enforces the rule mechanically.

The cost is real. The rule removes `syntect`, so code blocks get one uniform
color instead of per-token highlighting. The user accepted this trade.

### Why features degrade instead of failing

A malformed diagram must not blank the document. Unknown LaTeX commands pass
through verbatim, so `\alpha + \obscure` renders `α + \obscure`. Unsupported
mermaid diagrams render as a plain code block.

## Architecture

The core principle: **`render/` is pure**. It takes source text and a width.
It returns styled lines. It does no file access and no terminal access. It
does not depend on `ratatui`.

This boundary puts every hard problem — markdown, math, diagrams, wrapping,
tables — in code that needs no terminal to test.

```
src/
  main.rs        wire-up, terminal guard, panic hook
  cli.rs         clap: rtfm <FILE> [--width N] [--no-color]
  render/        ══ PURE: no IO, no terminal, no ratatui ══
    mod.rs       render(source, width) -> RenderedDoc
    markdown.rs  pulldown-cmark events -> RLine
    table.rs     two-phase GFM table layout
    math.rs      fn to_unicode(&str) -> String
    diagram.rs   wraps mermaid-text, catches panics
    wrap.rs      grapheme-level wrapping
    theme.rs     fn style(Role) -> Style   (ONLY place a color is named)
  app/
    mod.rs       state: scroll anchor, focused link, search
    history.rs   back-stack of (path, scroll anchor)
    resolve.rs   link string -> LinkTarget
  ui.rs          ratatui draw + key mapping     <- touches terminal
  watch.rs       notify -> Reload events        <- touches filesystem
```

### Boundary types

`RenderedDoc` must not hold `ratatui::text::Line`. `ui.rs` converts at draw
time.

```rust
pub struct RenderedDoc {
    pub lines:   Vec<RLine>,
    pub links:   Vec<Link>,              // indexed by LinkId
    pub anchors: HashMap<String, usize>, // GitHub slug -> line index
}

pub struct RLine {
    pub spans:  Vec<RSpan>,
    pub src:    Range<usize>,   // byte range in the source
    pub kind:   LineKind,
    pub indent: u16,
}

pub struct RSpan {
    pub text: String,
    pub role: Role,
    pub link: Option<LinkId>,
}

pub enum LineKind {
    Flow,                            // wraps
    Pre { intrinsic_width: usize },  // clips, never wraps
}

pub enum Role {
    Text, Emph, Strong, Code, Heading(u8),
    Link, ListMarker, Quote, Rule, Math, TableRule,
}

pub struct LinkId(u32);

pub struct Link {
    pub id:    LinkId,
    pub dest:  String,          // raw string; app/ resolves it
    pub label: String,
    pub src:   Range<usize>,
}
```

Three properties make this shape correct.

1. **The theme applies at draw time.** Snapshots stay color-free. `--no-color`
   becomes a one-line change, not a re-render.
2. **`LinkId` survives wrapping.** A wrapped link covers several spans. Index
   the link by ID, and every fragment highlights correctly at no cost. Cycle
   order comes from the ID, so it does not depend on layout. An index pair of
   `(line, span)` cannot do this; it breaks on exactly the long links a reader
   most wants to follow.
3. **`RLine.src` anchors the scroll.** Store the scroll position as a source
   byte offset, not a line number. A re-wrap or a reload changes the line
   count. The byte offset stays valid. One mechanism therefore serves both
   watching and resize.

### Why `dest` stays a raw string

`render/` has no base directory, so it cannot resolve a path. `app/resolve.rs`
converts `dest` into `LinkTarget::{LocalFile, Anchor, External}`, because the
base directory belongs to the history entry. Link following therefore never
touches `render/`.

### Event loop

Use no async runtime. An input thread and the `notify` watcher both feed one
`mpsc` channel.

```rust
enum AppEvent { Key(KeyEvent), Resize(u16, u16), Reload }
```

The main loop blocks on `recv()`, then drains the channel with `try_recv` and
keeps only the last `Resize`. Dragging a window edge emits a burst of resize
events. Re-wrap only when the **width** changes. A height change needs none.

## Hard parts

**Wrapping styled spans.** A break opportunity can fall between two spans.
`**bold**text` has no space at the boundary. Do not wrap span by span. Flatten
to graphemes that carry `(role, link)`, break, then re-coalesce.

```rust
fn wrap_block(spans: &[RSpan], width: usize, first_indent: u16, hang_indent: u16) -> Vec<RLine>
```

**GFM tables.** `pulldown-cmark` streams cells as nested events, so the whole
table must be buffered before columns can be measured. No other block needs
this two-phase pass. Measure min and max width per column, allocate under the
width budget, wrap each cell, set row height to the tallest cell, then re-emit
borders per visual row. Read alignment from `Tag::Table(Vec<Alignment>)`.

**Blockquote width is recursive.** A `│ ` prefix consumes width and repeats on
every wrapped line, so nested quotes pass a reduced budget down:
`render_blocks(events, width_budget, prefix: &[RSpan])`.

**Preformatted blocks must not wrap.** Code blocks and mermaid art clip
horizontally instead. Hold one global `hscroll: u16` in `app/` and apply it
only to `LineKind::Pre`. Measure in display columns; never split a wide
grapheme.

## Testing

`ratatui::backend::TestBackend` runs headless. Everything in `render/` is pure
and needs no backend at all.

Snapshot two artifacts per fixture, and never snapshot a `Style`:

1. `fn to_plain(&RenderedDoc) -> String` — catches layout, wrap, and table
   regressions in a readable diff.
2. `fn to_role_map(&RenderedDoc) -> String` — same geometry, one character per
   cell (`h` heading, `c` code, `l` link, `.` plain). It diffs as a picture.

One test enforces the color rule:

```rust
for r in Role::ALL {
    let s = theme::style(r);
    assert!(s.bg.is_none());
    assert!(matches!(s.fg, None | Some(Color::Indexed(0..=15))));
}
```

A property test protects wrapping: the whitespace-normalized concatenation of
wrapped lines must equal the input. Dropped characters are the most common
wrapping bug.

## Hazards

- **Sanitize the source.** Strip C0 and ESC bytes. `ratatui` does not sanitize
  span text, so a stray `\x1b` in a `.md` file can corrupt the terminal. Strip
  `\r` and expand tabs too.
- **Watch the parent directory.** Editors save by atomic rename, so a watcher
  on the file inode stops firing after the first save. Filter events for the
  path and debounce about 100 ms. Tolerate `ENOENT` during the rename window.
- **Move the watch with the reader.** One file is watched at a time, so a link
  jump must drop the old watch and start a new one on the file now on screen.
  Discard any pending reload at the same time; that event belongs to the file
  the reader just left.
- **`mermaid-text` can panic.** A panic inside it kills the TUI. Wrap the call
  in `catch_unwind` and fall back to a code block.
- **Restore the terminal on panic.** Install `std::panic::set_hook` to disable
  raw mode, leave the alternate screen, and show the cursor. Add a
  `TerminalGuard: Drop` for the error path. Both call one `restore()`.
- **Graphemes, not chars.** `unicode-width` is char-based, so combining marks
  and ZWJ emoji break clipping. Use `unicode-segmentation` and make the
  grapheme the atom. Treat East-Asian Ambiguous as narrow.
- **Normalize paths lexically.** Do not call `canonicalize`; it resolves
  symlinks and fails on paths that do not exist. Split on `#` before resolving.
- **Never exit on a bad link.** Show a transient status line instead.
- **Respect `NO_COLOR`.** That variable, and a non-TTY stdout, imply
  `--no-color`.

## Keys

`j`/`k` line · `Ctrl-D`/`Ctrl-U` half-page · `Ctrl-F`/`Ctrl-B` page · `gg`/`G`
top and bottom · `Tab`/`Shift-Tab` cycle links · `Enter` follow · `Ctrl-O`
back · `/` `n` `N` search · `r` reload · `?` help · `q` quit.

Local `.md` links open in the window. External URLs show in the status bar.
A viewer must not launch a browser as a side effect.

## Milestones

1. Skeleton — cli, load, alternate screen, scroll raw text, quit, panic hook.
2. Core render — events to `RLine`, wrapping, theme, anchors.
3. Tables.
4. Math.
5. Mermaid.
6. Links and history.
7. Watch.
8. Search.

## Dependencies

```toml
ratatui = "0.30"
crossterm = "0.29"
pulldown-cmark = "0.13"    # ENABLE_MATH, GFM, TABLES, STRIKETHROUGH, TASKLISTS
mermaid-text = "0.57"
notify = "8.2"             # 9.0 is a release candidate; pin 8.2
clap = { version = "4.6", features = ["derive"] }
unicode-width = "0.2"
unicode-segmentation = "1"
anyhow = "1"

[dev-dependencies]
insta = { version = "1.48", features = ["glob"] }
```

All versions are verified on crates.io. `Options::ENABLE_MATH` is verified to
emit `Event::InlineMath` and `Event::DisplayMath`, so no hand-written `$...$`
scanner is needed.
