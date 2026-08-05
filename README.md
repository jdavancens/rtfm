# rtfm

A persistent terminal markdown viewer. LaTeX, mermaid, and colors that match
your shell theme.

## Install

```sh
brew install jdavancens/tap/rtfm
```

Or from source:

```sh
cargo install --locked --git https://github.com/jdavancens/rtfm
```

## Usage

```sh
rtfm README.md
rtfm --watch notes.md
```

| Flag | Effect |
|---|---|
| `--watch` | Re-render when the file changes, keeping your place |
| `--width N` | Wrap to `N` columns instead of the terminal width |
| `--no-color` | Plain output. `NO_COLOR` and a non-TTY stdout do the same |

## Keys

| Key | Action |
|---|---|
| `j` `k` | Line up and down |
| `Ctrl-D` `Ctrl-U` | Half page |
| `Ctrl-F` `Ctrl-B` | Full page |
| `gg` `G` | Top and bottom |
| `Tab` `Shift-Tab` | Cycle links |
| `Enter` | Follow the focused link |
| `Ctrl-O` | Back |
| `/` `n` `N` | Search, next, previous |
| `q` | Quit |

Local `.md` links open in the window. External links show their address rather
than opening a browser.

## What it renders

- **Markdown** — headings, emphasis, lists, task lists, blockquotes, rules, and
  GFM tables with alignment.
- **LaTeX** — `$x^2 + \alpha$` becomes `x² + α`. Inline substitution only, with
  no stacked layout.
- **Mermaid** — ` ```mermaid ` fences become Unicode box art. Flowcharts,
  sequence, class, ER and more.
- **Code** — comments dim and strings green, for about 50 languages.
- **Color from your terminal** — only the 16 indexed ANSI colors, and never a
  background, so Gruvbox, Solarized and Dracula work unconfigured.

Anything rtfm cannot render degrades rather than failing. Unknown LaTeX passes
through as written, and a diagram that will not parse falls back to a code
block.

## Development

```sh
cargo test
```

`dev/pty_run.py` runs the binary in a pty and prints the rendered screen, which
a pipe cannot do. See [docs/design.md](docs/design.md) for the architecture.

## License

MIT
