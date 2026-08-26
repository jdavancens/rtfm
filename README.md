# rtfm

[![ci](https://github.com/jdavancens/rtfm/actions/workflows/ci.yml/badge.svg)](https://github.com/jdavancens/rtfm/actions/workflows/ci.yml)

A persistent terminal markdown viewer. LaTeX, mermaid, and colors that match
your shell theme.

## Install

```sh
brew install jdavancens/tap/rtfm
```

Or grab a binary for your platform from
[Releases](https://github.com/jdavancens/rtfm/releases), or build it yourself:

```sh
cargo install --locked --git https://github.com/jdavancens/rtfm
```

`brew install --HEAD rtfm` builds from source instead of downloading a binary.

## Usage

```sh
rtfm README.md
```

rtfm re-renders whenever the file on screen changes on disk, and keeps your
place. Follow a link and the new file is watched instead.

| Flag | Effect |
|---|---|
| `--width N` | Wrap to `N` columns instead of the terminal width |
| `--no-color` | Plain output. `NO_COLOR` and a non-TTY stdout do the same |

## Keys

| Key | Action |
|---|---|
| `j` `k` `↑` `↓` | Line up and down |
| `Ctrl-D` `Ctrl-U` | Half page |
| `Ctrl-F` `Ctrl-B` `PgUp` `PgDn` | Full page |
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
- **Code** — comments dim and strings green, for about 70 languages.
- **Color from your terminal** — only the 16 indexed ANSI colors, and never a
  background, so Gruvbox, Solarized and Dracula work unconfigured.

Anything rtfm cannot render degrades rather than failing. Unknown LaTeX passes
through as written, and a diagram that will not parse falls back to a code
block.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`dev/pty_run.py` runs the binary in a pty and prints the rendered screen, which
a pipe cannot do. It needs `pyte`.

See [docs/design.md](docs/design.md) for the architecture.

## License

MIT
