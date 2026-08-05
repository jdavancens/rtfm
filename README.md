# rtfm

Read markdown in your terminal, in a window that stays open.

`cat` shows raw syntax. Renderers like `glow` print once and exit, so the
document scrolls away. `rtfm` keeps a window open and takes vim keys.

```sh
rtfm README.md
rtfm --watch notes.md
```

## What it renders

- **Markdown** — headings, emphasis, code, lists, task lists, blockquotes,
  rules, and GFM tables with alignment.
- **LaTeX** — `$x^2 + \alpha$` becomes `x² + α`, and `$$\frac{a}{b}$$` becomes
  `(a)/(b)`. Substitution is on one line; there is no stacked layout.
- **Mermaid** — ` ```mermaid ` fences are drawn as Unicode box art. Flowcharts,
  sequence, class, ER and more.
- **Code** — comments dim and string literals green, for about 50 languages.
  This is not full syntax highlighting. Those two are what make code scannable,
  and they are what 16 colors can carry honestly.
- **Color that matches your shell.** rtfm uses only the 16 indexed ANSI colors
  and never sets a background, so your terminal's own palette shows through.
  Gruvbox, Solarized, Dracula all work with no configuration.

Anything rtfm cannot render degrades instead of failing. An unknown LaTeX
command passes through as written, and a diagram that will not parse falls back
to a code block. Nothing is silently dropped.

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

Local `.md` links open in the window and `Ctrl-O` returns. External links show
their address rather than opening a browser: a viewer should not have
outward-facing side effects you did not ask for.

## Options

| Flag | Effect |
|---|---|
| `--watch` | Re-render when the file changes, keeping your place |
| `--width N` | Wrap to `N` columns instead of the terminal width |
| `--no-color` | Plain output. `NO_COLOR` and a non-TTY stdout do the same |

## Build

```sh
cargo build --release
cargo test
```

`dev/pty_run.py` drives the built binary inside a pty and prints the rendered
screen. A TUI cannot be checked through a pipe, so use it to see real output:

```sh
python3 dev/pty_run.py --size 80x24 --keys q -- fixtures/kitchen-sink.md
```

It needs `pyte`. The `--edit` flag rewrites the file mid-run to exercise
`--watch`.

## Design

`src/render/` is pure. It takes source text and a width and returns styled
lines. It performs no file access, no terminal access, and does not depend on
`ratatui`. Every hard part — wrapping, tables, math, diagrams — is therefore
testable without a terminal.

Two consequences worth knowing:

- The theme lives outside `render/` and is applied at draw time, so snapshots
  stay free of styling and `--no-color` costs one branch.
- Wrapping flattens spans to graphemes that carry their own role and link, then
  re-joins them. A break can fall between two spans (`**bold**text`), and the
  grapheme is the unit so combining marks and ZWJ emoji survive.

Links are identified by id rather than by position, so a link broken across
lines still highlights in full. Scroll position is stored as a source byte
offset rather than a line number, so it survives both a reload and a re-wrap.

See [docs/design.md](docs/design.md) for the full design.

## License

MIT. See [LICENSE](LICENSE).
