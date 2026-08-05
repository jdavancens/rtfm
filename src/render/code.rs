//! Mark comments and strings inside a code block.
//!
//! This is deliberately not a syntax highlighter. It finds the two things that
//! make code scannable — comments and string literals — and leaves everything
//! else alone. Full highlighting would need a tokenizer per language and more
//! colors than the 16-slot rule allows.
//!
//! A character scanner is used rather than regular expressions. Strings need
//! escape handling and block comments run across lines, and both are state
//! that a regex handles badly. The scanner is also one less dependency.

/// What a run of characters is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Plain,
    Comment,
    Str,
}

/// A string delimiter.
struct Delim {
    open: &'static str,
    /// Whether the literal may run past the end of a line.
    multiline: bool,
}

/// The comment and string rules for one family of languages.
struct Syntax {
    line_comment: &'static [&'static str],
    block_comment: &'static [(&'static str, &'static str)],
    /// Longest delimiter first, so `"""` is tried before `"`.
    strings: &'static [Delim],
    /// Whether a backslash escapes the next character inside a string.
    escape: bool,
}

#[rustfmt::skip]
const C_LIKE: Syntax = Syntax {
    line_comment: &["//"],
    block_comment: &[("/*", "*/")],
    strings: &[
        Delim { open: "\"", multiline: false },
        Delim { open: "'", multiline: false },
    ],
    escape: true,
};

#[rustfmt::skip]
const JS_LIKE: Syntax = Syntax {
    line_comment: &["//"],
    block_comment: &[("/*", "*/")],
    strings: &[
        Delim { open: "\"", multiline: false },
        Delim { open: "'", multiline: false },
        // A template literal runs across lines.
        Delim { open: "`", multiline: true },
    ],
    escape: true,
};

#[rustfmt::skip]
const PYTHON: Syntax = Syntax {
    line_comment: &["#"],
    block_comment: &[],
    strings: &[
        Delim { open: "\"\"\"", multiline: true },
        Delim { open: "'''", multiline: true },
        Delim { open: "\"", multiline: false },
        Delim { open: "'", multiline: false },
    ],
    escape: true,
};

#[rustfmt::skip]
const HASH: Syntax = Syntax {
    line_comment: &["#"],
    block_comment: &[],
    strings: &[
        Delim { open: "\"", multiline: false },
        Delim { open: "'", multiline: false },
    ],
    escape: true,
};

#[rustfmt::skip]
const SQL: Syntax = Syntax {
    line_comment: &["--"],
    block_comment: &[("/*", "*/")],
    strings: &[
        Delim { open: "'", multiline: false },
        Delim { open: "\"", multiline: false },
    ],
    escape: false,
};

#[rustfmt::skip]
const LUA: Syntax = Syntax {
    line_comment: &["--"],
    block_comment: &[("--[[", "]]")],
    strings: &[
        Delim { open: "\"", multiline: false },
        Delim { open: "'", multiline: false },
    ],
    escape: true,
};

#[rustfmt::skip]
const HASKELL: Syntax = Syntax {
    line_comment: &["--"],
    block_comment: &[("{-", "-}")],
    strings: &[Delim { open: "\"", multiline: false }],
    escape: true,
};

#[rustfmt::skip]
const LISP: Syntax = Syntax {
    line_comment: &[";"],
    block_comment: &[],
    strings: &[Delim { open: "\"", multiline: false }],
    escape: true,
};

#[rustfmt::skip]
const MARKUP: Syntax = Syntax {
    line_comment: &[],
    block_comment: &[("<!--", "-->")],
    strings: &[Delim { open: "\"", multiline: false }],
    escape: false,
};

#[rustfmt::skip]
const CSS: Syntax = Syntax {
    line_comment: &[],
    block_comment: &[("/*", "*/")],
    strings: &[
        Delim { open: "\"", multiline: false },
        Delim { open: "'", multiline: false },
    ],
    escape: true,
};

/// The rules for a fence language, if rtfm knows it.
fn syntax_for(lang: &str) -> Option<&'static Syntax> {
    // A fence may carry extra words, such as `rust,ignore`.
    let name = lang
        .split(|c: char| c.is_whitespace() || c == ',')
        .next()
        .unwrap_or("")
        .to_lowercase();

    Some(match name.as_str() {
        "rust" | "rs" | "c" | "h" | "cpp" | "c++" | "cc" | "hpp" | "java" | "go" | "swift"
        | "kotlin" | "kt" | "scala" | "cs" | "csharp" | "dart" | "php" | "zig" => &C_LIKE,
        "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "json5" => &JS_LIKE,
        "python" | "py" => &PYTHON,
        "sh" | "bash" | "zsh" | "shell" | "console" | "fish" | "ruby" | "rb" | "perl" | "r"
        | "yaml" | "yml" | "toml" | "ini" | "conf" | "dockerfile" | "makefile" | "make" | "nix"
        | "elixir" | "ex" => &HASH,
        "sql" | "postgres" | "mysql" => &SQL,
        "lua" => &LUA,
        "haskell" | "hs" | "elm" => &HASKELL,
        "lisp" | "clojure" | "clj" | "scheme" | "racket" | "el" => &LISP,
        "html" | "xml" | "svg" | "vue" => &MARKUP,
        "css" | "scss" | "less" => &CSS,
        _ => return None,
    })
}

/// Whether `needle` begins at `at`.
fn matches_at(chars: &[char], at: usize, needle: &str) -> bool {
    needle
        .chars()
        .enumerate()
        .all(|(offset, c)| chars.get(at + offset) == Some(&c))
}

/// Classify every character of the block.
///
/// Working one character at a time keeps the multi-line cases — a block
/// comment or a triple-quoted string — correct by construction.
fn classify(chars: &[char], syn: &Syntax) -> Vec<Piece> {
    let mut out = vec![Piece::Plain; chars.len()];
    let mut i = 0;

    while i < chars.len() {
        if syn.line_comment.iter().any(|t| matches_at(chars, i, t)) {
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            out[start..i].fill(Piece::Comment);
            continue;
        }

        if let Some((open, close)) = syn
            .block_comment
            .iter()
            .find(|(o, _)| matches_at(chars, i, o))
        {
            let start = i;
            i += open.chars().count();
            while i < chars.len() && !matches_at(chars, i, close) {
                i += 1;
            }
            i = (i + close.chars().count()).min(chars.len());
            out[start..i].fill(Piece::Comment);
            continue;
        }

        if let Some(delim) = syn.strings.iter().find(|d| matches_at(chars, i, d.open)) {
            let start = i;
            let width = delim.open.chars().count();
            i += width;
            while i < chars.len() {
                if syn.escape && chars[i] == '\\' {
                    i = (i + 2).min(chars.len());
                    continue;
                }
                // An unterminated single-line string stops at the newline
                // rather than swallowing the rest of the block.
                if !delim.multiline && chars[i] == '\n' {
                    break;
                }
                if matches_at(chars, i, delim.open) {
                    i += width;
                    break;
                }
                i += 1;
            }
            let end = i.min(chars.len());
            out[start..end].fill(Piece::Str);
            continue;
        }

        i += 1;
    }

    out
}

/// Split a code block into per-line runs of text and kind.
///
/// Returns `None` for a language rtfm does not know, so the caller can render
/// the block plainly.
pub fn highlight(text: &str, lang: &str) -> Option<Vec<Vec<(String, Piece)>>> {
    let syn = syntax_for(lang)?;
    let chars: Vec<char> = text.chars().collect();
    let marks = classify(&chars, syn);

    let mut lines = Vec::new();
    let mut row: Vec<(String, Piece)> = Vec::new();

    for (idx, &c) in chars.iter().enumerate() {
        if c == '\n' {
            lines.push(std::mem::take(&mut row));
            continue;
        }
        match row.last_mut() {
            Some((text, kind)) if *kind == marks[idx] => text.push(c),
            _ => row.push((c.to_string(), marks[idx])),
        }
    }
    lines.push(row);

    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind of each run on a single line.
    fn runs(code: &str, lang: &str) -> Vec<(String, Piece)> {
        highlight(code, lang).expect("known language").remove(0)
    }

    fn kinds(code: &str, lang: &str) -> Vec<Piece> {
        runs(code, lang).into_iter().map(|(_, k)| k).collect()
    }

    #[test]
    fn an_unknown_language_is_not_highlighted() {
        assert!(highlight("some text", "brainfuck").is_none());
        assert!(highlight("some text", "").is_none());
    }

    #[test]
    fn a_line_comment_is_marked() {
        let got = runs("let x = 1; // note", "rust");
        assert_eq!(got.last().unwrap().1, Piece::Comment);
        assert_eq!(got.last().unwrap().0, "// note");
    }

    #[test]
    fn a_string_is_marked() {
        let got = runs(r#"let s = "hello";"#, "rust");
        let strings: Vec<&str> = got
            .iter()
            .filter(|(_, k)| *k == Piece::Str)
            .map(|(t, _)| t.as_str())
            .collect();
        assert_eq!(strings, vec!["\"hello\""]);
    }

    #[test]
    fn an_escaped_quote_does_not_end_a_string() {
        let got = runs(r#"let s = "a\"b"; x"#, "rust");
        let strings: Vec<&str> = got
            .iter()
            .filter(|(_, k)| *k == Piece::Str)
            .map(|(t, _)| t.as_str())
            .collect();
        assert_eq!(strings, vec![r#""a\"b""#]);
    }

    #[test]
    fn code_with_neither_is_all_plain() {
        assert_eq!(kinds("let x = 1 + 2;", "rust"), vec![Piece::Plain]);
    }

    #[test]
    fn a_comment_marker_inside_a_string_is_not_a_comment() {
        let got = runs(r#"let u = "http://x";"#, "rust");
        assert!(
            got.iter().all(|(_, k)| *k != Piece::Comment),
            "the // inside the string was treated as a comment: {got:?}"
        );
    }

    #[test]
    fn a_quote_inside_a_comment_does_not_open_a_string() {
        let got = runs("// it's fine", "rust");
        assert!(got.iter().all(|(_, k)| *k == Piece::Comment));
    }

    #[test]
    fn a_block_comment_spans_lines() {
        let lines = highlight("a\n/* one\ntwo */\nb", "rust").unwrap();
        assert_eq!(lines[1][0].1, Piece::Comment);
        assert_eq!(lines[2][0].1, Piece::Comment);
        // The code after the comment closes is plain again.
        assert_eq!(lines[3][0].1, Piece::Plain);
    }

    #[test]
    fn a_python_docstring_spans_lines() {
        let lines = highlight("def f():\n    \"\"\"Doc.\n    More.\"\"\"\n    pass", "py").unwrap();
        // The indent is plain, then the docstring opens.
        assert_eq!(lines[1].last().unwrap().1, Piece::Str);
        // This line lies wholly inside the string, so it is a single run.
        assert_eq!(lines[2].len(), 1);
        assert_eq!(lines[2][0].1, Piece::Str);
        // The string closed, so the code after it is plain again.
        assert!(lines[3].iter().all(|(_, k)| *k == Piece::Plain));
    }

    #[test]
    fn a_hash_comment_works_for_shell() {
        let got = runs("echo hi # note", "bash");
        assert_eq!(got.last().unwrap().1, Piece::Comment);
    }

    #[test]
    fn a_template_literal_spans_lines_in_javascript() {
        let lines = highlight("const a = `one\ntwo`;", "js").unwrap();
        assert_eq!(lines[0].last().unwrap().1, Piece::Str);
        assert_eq!(lines[1][0].1, Piece::Str);
    }

    #[test]
    fn an_unterminated_string_stops_at_the_line_end() {
        // Otherwise one stray quote would colour the rest of the block.
        let lines = highlight("let s = \"oops\nlet t = 1;", "rust").unwrap();
        assert!(
            lines[1].iter().all(|(_, k)| *k != Piece::Str),
            "the unterminated string leaked onto the next line"
        );
    }

    #[test]
    fn a_fence_with_extra_words_still_resolves() {
        assert!(highlight("// x", "rust,ignore").is_some());
        assert!(highlight("// x", "rust no_run").is_some());
    }

    #[test]
    fn the_line_count_matches_the_source() {
        let code = "a\nb\nc";
        assert_eq!(highlight(code, "rust").unwrap().len(), 3);
    }

    #[test]
    fn every_character_survives_highlighting() {
        let code = "fn main() {\n    // hi\n    let s = \"x\";\n}";
        let joined: String = highlight(code, "rust")
            .unwrap()
            .iter()
            .map(|row| row.iter().map(|(t, _)| t.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(joined, code);
    }
}
