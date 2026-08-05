//! Convert LaTeX math to a single line of Unicode.
//!
//! There is no 2D layout here. A fraction becomes `(a)/(b)` rather than a
//! stacked pair, because stacking needs a box model the viewer does not have.
//!
//! Conversion is best effort and never fails. An unknown command passes
//! through verbatim, so `\alpha + \obscure` renders `α + \obscure`. Showing
//! most of an expression beats showing none of it.

/// LaTeX command to Unicode character.
///
/// A command missing from this table passes through verbatim.
#[rustfmt::skip]
const SYMBOLS: &[(&str, &str)] = &[
    // Lower-case Greek
    ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"),
    ("epsilon", "ε"), ("varepsilon", "ε"), ("zeta", "ζ"), ("eta", "η"),
    ("theta", "θ"), ("vartheta", "ϑ"), ("iota", "ι"), ("kappa", "κ"),
    ("lambda", "λ"), ("mu", "μ"), ("nu", "ν"), ("xi", "ξ"),
    ("pi", "π"), ("varpi", "ϖ"), ("rho", "ρ"), ("varrho", "ϱ"),
    ("sigma", "σ"), ("varsigma", "ς"), ("tau", "τ"), ("upsilon", "υ"),
    ("phi", "φ"), ("varphi", "ϕ"), ("chi", "χ"), ("psi", "ψ"),
    ("omega", "ω"),
    // Upper-case Greek
    ("Gamma", "Γ"), ("Delta", "Δ"), ("Theta", "Θ"), ("Lambda", "Λ"),
    ("Xi", "Ξ"), ("Pi", "Π"), ("Sigma", "Σ"), ("Upsilon", "Υ"),
    ("Phi", "Φ"), ("Psi", "Ψ"), ("Omega", "Ω"),
    // Big operators
    ("sum", "∑"), ("prod", "∏"), ("coprod", "∐"), ("int", "∫"),
    ("iint", "∬"), ("iiint", "∭"), ("oint", "∮"), ("bigcup", "⋃"),
    ("bigcap", "⋂"), ("bigoplus", "⨁"), ("bigotimes", "⨂"),
    // Binary operators
    ("pm", "±"), ("mp", "∓"), ("times", "×"), ("div", "÷"),
    ("cdot", "·"), ("ast", "∗"), ("star", "⋆"), ("circ", "∘"),
    ("bullet", "∙"), ("oplus", "⊕"), ("ominus", "⊖"), ("otimes", "⊗"),
    ("oslash", "⊘"), ("odot", "⊙"), ("cup", "∪"), ("cap", "∩"),
    ("setminus", "∖"), ("wedge", "∧"), ("vee", "∨"),
    // Relations
    ("leq", "≤"), ("le", "≤"), ("geq", "≥"), ("ge", "≥"),
    ("neq", "≠"), ("ne", "≠"), ("equiv", "≡"), ("approx", "≈"),
    ("cong", "≅"), ("sim", "∼"), ("simeq", "≃"), ("propto", "∝"),
    ("ll", "≪"), ("gg", "≫"), ("subset", "⊂"), ("supset", "⊃"),
    ("subseteq", "⊆"), ("supseteq", "⊇"), ("in", "∈"), ("notin", "∉"),
    ("ni", "∋"), ("perp", "⊥"), ("parallel", "∥"), ("mid", "∣"),
    // Arrows
    ("rightarrow", "→"), ("to", "→"), ("leftarrow", "←"),
    ("gets", "←"), ("leftrightarrow", "↔"), ("Rightarrow", "⇒"),
    ("implies", "⇒"), ("Leftarrow", "⇐"), ("Leftrightarrow", "⇔"),
    ("iff", "⇔"), ("mapsto", "↦"), ("uparrow", "↑"), ("downarrow", "↓"),
    ("longrightarrow", "⟶"), ("longleftarrow", "⟵"),
    // Miscellaneous
    ("infty", "∞"), ("partial", "∂"), ("nabla", "∇"), ("forall", "∀"),
    ("exists", "∃"), ("nexists", "∄"), ("emptyset", "∅"),
    ("varnothing", "∅"), ("aleph", "ℵ"), ("hbar", "ℏ"), ("ell", "ℓ"),
    ("Re", "ℜ"), ("Im", "ℑ"), ("wp", "℘"), ("angle", "∠"),
    ("triangle", "△"), ("square", "□"), ("diamond", "⋄"),
    ("therefore", "∴"), ("because", "∵"), ("ldots", "…"),
    ("cdots", "⋯"), ("vdots", "⋮"), ("ddots", "⋱"), ("prime", "′"),
    ("degree", "°"), ("checkmark", "✓"), ("dagger", "†"),
    ("neg", "¬"), ("lnot", "¬"), ("land", "∧"), ("lor", "∨"),
    ("mathbb{R}", "ℝ"), ("mathbb{N}", "ℕ"), ("mathbb{Z}", "ℤ"),
    ("mathbb{Q}", "ℚ"), ("mathbb{C}", "ℂ"),
    // Named functions keep their letters.
    ("sin", "sin"), ("cos", "cos"), ("tan", "tan"), ("log", "log"),
    ("ln", "ln"), ("exp", "exp"), ("lim", "lim"), ("max", "max"),
    ("min", "min"), ("det", "det"), ("gcd", "gcd"),
];

/// Commands that render as a single space.
const SPACING: &[&str] = &["quad", "qquad", ",", ";", ":", "!", " "];

fn lookup(name: &str) -> Option<&'static str> {
    SYMBOLS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// Unicode has superscripts for the digits and most lower-case letters, but
/// not all. `None` means the group must fall back to `^(...)`.
#[rustfmt::skip]
fn superscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰', '1' => '¹', '2' => '²', '3' => '³', '4' => '⁴',
        '5' => '⁵', '6' => '⁶', '7' => '⁷', '8' => '⁸', '9' => '⁹',
        '+' => '⁺', '-' => '⁻', '=' => '⁼', '(' => '⁽', ')' => '⁾',
        'a' => 'ᵃ', 'b' => 'ᵇ', 'c' => 'ᶜ', 'd' => 'ᵈ', 'e' => 'ᵉ',
        'f' => 'ᶠ', 'g' => 'ᵍ', 'h' => 'ʰ', 'i' => 'ⁱ', 'j' => 'ʲ',
        'k' => 'ᵏ', 'l' => 'ˡ', 'm' => 'ᵐ', 'n' => 'ⁿ', 'o' => 'ᵒ',
        'p' => 'ᵖ', 'r' => 'ʳ', 's' => 'ˢ', 't' => 'ᵗ', 'u' => 'ᵘ',
        'v' => 'ᵛ', 'w' => 'ʷ', 'x' => 'ˣ', 'y' => 'ʸ', 'z' => 'ᶻ',
        _ => return None,
    })
}

/// Unicode has far fewer subscripts than superscripts.
#[rustfmt::skip]
fn subscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀', '1' => '₁', '2' => '₂', '3' => '₃', '4' => '₄',
        '5' => '₅', '6' => '₆', '7' => '₇', '8' => '₈', '9' => '₉',
        '+' => '₊', '-' => '₋', '=' => '₌', '(' => '₍', ')' => '₎',
        'a' => 'ₐ', 'e' => 'ₑ', 'h' => 'ₕ', 'i' => 'ᵢ', 'j' => 'ⱼ',
        'k' => 'ₖ', 'l' => 'ₗ', 'm' => 'ₘ', 'n' => 'ₙ', 'o' => 'ₒ',
        'p' => 'ₚ', 'r' => 'ᵣ', 's' => 'ₛ', 't' => 'ₜ', 'u' => 'ᵤ',
        'v' => 'ᵥ', 'x' => 'ₓ',
        _ => return None,
    })
}

struct Lexer<'a> {
    chars: Vec<char>,
    pos: usize,
    src: &'a str,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    /// Read the body of a `{...}` group, honouring nesting.
    fn group_body(&mut self) -> String {
        let mut depth = 1;
        let mut out = String::new();
        while let Some(c) = self.bump() {
            match c {
                '{' => {
                    depth += 1;
                    out.push(c);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// Read the argument of a command or a script: either a braced group or a
    /// single item.
    fn argument(&mut self) -> String {
        match self.peek() {
            Some('{') => {
                self.bump();
                self.group_body()
            }
            Some('\\') => {
                self.bump();
                let name = self.command_name();
                format!("\\{name}")
            }
            Some(_) => self.bump().map(String::from).unwrap_or_default(),
            None => String::new(),
        }
    }

    fn command_name(&mut self) -> String {
        // A non-alphabetic command is always one character, such as `\,`.
        match self.peek() {
            Some(c) if !c.is_alphabetic() => {
                self.bump();
                c.to_string()
            }
            _ => {
                let mut name = String::new();
                while let Some(c) = self.peek() {
                    if c.is_alphabetic() {
                        name.push(c);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                name
            }
        }
    }
}

/// Map a script group through `f`, or fall back to `marker(...)` notation.
fn script(body: &str, marker: char, f: fn(char) -> Option<char>) -> String {
    let converted = to_unicode(body);
    let mapped: Option<String> = converted.chars().map(f).collect();
    match mapped {
        Some(s) if !s.is_empty() => s,
        _ => format!("{marker}({converted})"),
    }
}

pub fn to_unicode(latex: &str) -> String {
    let mut lex = Lexer::new(latex);
    let mut out = String::new();

    while let Some(c) = lex.peek() {
        match c {
            '\\' => {
                lex.bump();
                let name = lex.command_name();

                if SPACING.contains(&name.as_str()) {
                    out.push(' ');
                    continue;
                }

                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let num = lex.argument();
                        let den = lex.argument();
                        out.push_str(&format!("({})/({})", to_unicode(&num), to_unicode(&den)));
                    }
                    "sqrt" => {
                        let body = lex.argument();
                        out.push_str(&format!("√({})", to_unicode(&body)));
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" => {
                        let body = lex.argument();
                        out.push_str(&to_unicode(&body));
                    }
                    "left" | "right" | "big" | "Big" | "bigg" | "Bigg" => {}
                    _ => {
                        // `\mathbb{R}` and similar are keyed with the argument.
                        if lex.peek() == Some('{') {
                            let save = lex.pos;
                            lex.bump();
                            let arg = lex.group_body();
                            let keyed = format!("{name}{{{arg}}}");
                            if let Some(sym) = lookup(&keyed) {
                                out.push_str(sym);
                                continue;
                            }
                            lex.pos = save;
                        }
                        match lookup(&name) {
                            Some(sym) => out.push_str(sym),
                            // Unknown. Keep the source so the reader still
                            // sees what was written. The braces stay too:
                            // `\vec{v}` reads as a vector, while `\vecv`
                            // would read as a typo.
                            None => {
                                out.push('\\');
                                out.push_str(&name);
                                if lex.peek() == Some('{') {
                                    lex.bump();
                                    let body = lex.group_body();
                                    out.push('{');
                                    out.push_str(&to_unicode(&body));
                                    out.push('}');
                                }
                            }
                        }
                    }
                }
            }
            '^' => {
                lex.bump();
                let body = lex.argument();
                out.push_str(&script(&body, '^', superscript));
            }
            '_' => {
                lex.bump();
                let body = lex.argument();
                out.push_str(&script(&body, '_', subscript));
            }
            '{' => {
                lex.bump();
                let body = lex.group_body();
                out.push_str(&to_unicode(&body));
            }
            '}' => {
                lex.bump();
            }
            _ => {
                out.push(c);
                lex.bump();
            }
        }
    }

    let _ = lex.src;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_command_passes_through() {
        assert_eq!(to_unicode(r"\alpha \nope"), r"α \nope");
    }

    #[test]
    fn greek_letters_convert() {
        assert_eq!(to_unicode(r"\alpha\beta\gamma"), "αβγ");
        assert_eq!(to_unicode(r"\Delta\Omega"), "ΔΩ");
    }

    #[test]
    fn operators_convert() {
        assert_eq!(to_unicode(r"\sum \int \pm \times \infty"), "∑ ∫ ± × ∞");
    }

    #[test]
    fn relations_and_arrows_convert() {
        assert_eq!(
            to_unicode(r"a \leq b \rightarrow c \neq d"),
            "a ≤ b → c ≠ d"
        );
    }

    #[test]
    fn a_digit_superscript_becomes_unicode() {
        assert_eq!(to_unicode("x^2"), "x²");
    }

    #[test]
    fn a_grouped_superscript_becomes_unicode() {
        assert_eq!(to_unicode("x^{12}"), "x¹²");
    }

    #[test]
    fn a_digit_subscript_becomes_unicode() {
        assert_eq!(to_unicode("H_2O"), "H₂O");
    }

    #[test]
    fn a_letter_subscript_becomes_unicode() {
        assert_eq!(to_unicode("a_i"), "aᵢ");
    }

    #[test]
    fn a_script_with_no_unicode_form_falls_back_to_parentheses() {
        // Capital Q has no superscript form, so the whole group falls back.
        assert_eq!(to_unicode("x^{Q}"), "x^(Q)");
    }

    #[test]
    fn a_fraction_becomes_a_division() {
        assert_eq!(to_unicode(r"\frac{a}{b}"), "(a)/(b)");
    }

    #[test]
    fn a_root_becomes_a_radical() {
        assert_eq!(to_unicode(r"\sqrt{x}"), "√(x)");
    }

    #[test]
    fn plain_braces_are_dropped() {
        assert_eq!(to_unicode("{x}"), "x");
    }

    #[test]
    fn spacing_commands_become_a_space() {
        assert_eq!(to_unicode(r"a\,b\;c"), "a b c");
    }

    #[test]
    fn a_sum_with_both_limits_converts() {
        assert_eq!(to_unicode(r"\sum_{i=0}^{n}"), "∑ᵢ₌₀ⁿ");
    }

    #[test]
    fn plain_text_is_unchanged() {
        assert_eq!(to_unicode("a + b = c"), "a + b = c");
    }

    #[test]
    fn a_command_with_no_argument_keeps_its_backslash() {
        assert_eq!(to_unicode(r"\undefined{x}"), r"\undefined{x}");
    }
}
