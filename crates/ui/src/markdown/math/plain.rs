//! A formula written in plain characters, for a formula inside a line of text (`$x^2$`): it
//! flows and wraps with the words around it. Letters keep their italic, scripts become the
//! small characters of Unicode where each one has its own (`x²`, `aᵢ`), and are written `^(…)`
//! otherwise; a fraction is written with a slash.

use super::{Accent, Class, Delim, Face, Node, TableKind};

/// The formula as runs of text, each in its face.
pub fn plain(nodes: &[Node]) -> Vec<(String, Face)> {
    let mut out = Out::default();
    out.list(nodes);
    out.runs
}

/// The class each node of a list takes, as TeX gives them: a binary operator with nothing to
/// operate on (a leading minus, one before a relation) is an ordinary sign. Spaces are passed
/// over.
pub(super) fn classes(nodes: &[Node]) -> Vec<Class> {
    let quiet = |node: &Node| matches!(node, Node::Space(_) | Node::Restyle(_));
    // One class per node: a list of the formula's few dozen pieces.
    let mut out: Vec<Class> = Vec::with_capacity(nodes.len());
    let mut before: Option<Class> = None;
    for node in nodes {
        let class = match class_of(node) {
            Class::Bin
                if matches!(
                    before,
                    None | Some(Class::Bin | Class::Rel | Class::Open | Class::Punct | Class::Op)
                ) =>
            {
                Class::Ord
            }
            c => c,
        };
        out.push(class);
        if !quiet(node) {
            before = Some(class);
        }
    }
    for k in 0..out.len() {
        if out[k] != Class::Bin {
            continue;
        }
        let after = (k + 1..nodes.len()).find(|&j| !quiet(&nodes[j]));
        if matches!(
            after.map(|j| out[j]),
            None | Some(Class::Rel | Class::Close | Class::Punct)
        ) {
            out[k] = Class::Ord;
        }
    }
    out
}

/// A node's own class, before its neighbours change it.
pub(super) fn class_of(node: &Node) -> Class {
    match node {
        Node::Atom { class, .. } => *class,
        Node::Scripts { base, .. } => class_of(base),
        Node::BigOp { .. } | Node::Function { .. } => Class::Op,
        Node::Sized { class, .. } => *class,
        // A fraction spaces as a delimited part does (TeX's inner atoms).
        Node::Delimited { .. } | Node::Frac { .. } => Class::Inner,
        Node::Space(_) | Node::Restyle(_) => Class::Inner,
        // An arrow with words over it is the arrow (`\xrightarrow`).
        Node::Stack { base, .. } if base.len() == 1 => class_of(&base[0]),
        _ => Class::Ord,
    }
}

/// Whether a node is a function's name, its scripts included (`\log_2`, `\sin^2`).
fn is_function(node: &Node) -> bool {
    match node {
        Node::Function { .. } => true,
        Node::Scripts { base, .. } => is_function(base),
        _ => false,
    }
}

#[derive(Default)]
struct Out {
    runs: Vec<(String, Face)>,
}

impl Out {
    fn push(&mut self, text: &str, face: Face) {
        if text.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some((last, f)) if *f == face => last.push_str(text),
            // Owned: the runs outlive the tree they are written from.
            _ => self.runs.push((text.to_string(), face)),
        }
    }

    fn upright(&mut self, text: &str) {
        self.push(text, Face::default());
    }

    fn list(&mut self, nodes: &[Node]) {
        let classes = classes(nodes);
        for (k, (node, class)) in nodes.iter().zip(classes.iter().copied()).enumerate() {
            // A function's name (and its scripts) stands apart from a term before it and from
            // its argument after it, not from a parenthesis or a sign (`n log₂ n`, `sin(x)`).
            let apart = |c: Option<&Class>| {
                c.is_some_and(|c| {
                    !matches!(
                        c,
                        Class::Open | Class::Close | Class::Punct | Class::Bin | Class::Rel
                    )
                })
            };
            if is_function(node) && k > 0 && apart(classes.get(k - 1)) {
                self.upright(" ");
            }
            if is_function(node) {
                self.node(node);
                if apart(classes.get(k + 1)) {
                    self.upright(" ");
                }
                continue;
            }
            match class {
                Class::Bin | Class::Rel => {
                    self.upright(" ");
                    self.node(node);
                    self.upright(" ");
                }
                Class::Punct => {
                    self.node(node);
                    self.upright(" ");
                }
                _ => self.node(node),
            }
        }
    }

    /// `nodes` in parentheses when an operator or a relation joins their terms (a fraction's
    /// part, a root's): `(a + b)/c`, but `n(n + 1)/2`.
    fn wrapped(&mut self, nodes: &[Node]) {
        let inner = match nodes {
            [Node::Group(inner)] => inner.as_slice(),
            _ => nodes,
        };
        // An operator inside parentheses of its own joins nothing outside them.
        let mut depth = 0usize;
        let simple = !classes(inner).iter().any(|c| match c {
            Class::Open => {
                depth += 1;
                false
            }
            Class::Close => {
                depth = depth.saturating_sub(1);
                false
            }
            Class::Bin | Class::Rel | Class::Punct => depth == 0,
            _ => false,
        });
        if simple {
            self.list(nodes);
        } else {
            self.upright("(");
            self.list(nodes);
            self.upright(")");
        }
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Atom { text, face, .. } | Node::Text { text, face } => self.push(text, *face),
            Node::Group(nodes) | Node::Boxed(nodes) => self.list(nodes),
            Node::Scripts { base, sub, sup } => {
                self.node(base);
                if let Some(sub) = sub {
                    self.script(sub, false);
                }
                if let Some(sup) = sup {
                    self.script(sup, true);
                }
            }
            Node::Frac { num, den, rule, .. } => {
                if *rule {
                    self.wrapped(num);
                    self.upright("/");
                    self.wrapped(den);
                } else {
                    // A binomial: its parentheses come from around it.
                    self.list(num);
                    self.upright(" ");
                    self.list(den);
                }
            }
            Node::Sqrt { index, body } => {
                match index.as_deref() {
                    None => self.upright("\u{221A}"),
                    Some([Node::Atom { text, .. }]) if text == "3" => self.upright("\u{221B}"),
                    Some([Node::Atom { text, .. }]) if text == "4" => self.upright("\u{221C}"),
                    Some(index) => {
                        self.script(index, true);
                        self.upright("\u{221A}");
                    }
                }
                self.wrapped(body);
            }
            Node::Delimited { left, body, right } => {
                self.upright(delimiter(*left));
                self.list(body);
                self.upright(delimiter(*right));
            }
            Node::Sized { delim, .. } => self.upright(delimiter(*delim)),
            Node::BigOp { text, .. } => self.upright(text),
            Node::Function { name, .. } => self.upright(name),
            Node::Accent {
                accent: Accent::Arrow,
                body,
            } => {
                // A vector in a line: in bold, as print writes one (a combining arrow lands
                // anywhere in most fonts).
                let mut inner = Out::default();
                inner.list(body);
                for (text, face) in inner.runs {
                    self.push(
                        &text,
                        Face {
                            bold: true,
                            italic: false,
                            ..face
                        },
                    );
                }
            }
            Node::Accent { accent, body } => {
                let mark = match accent {
                    Accent::Mark("\u{2C6}") => "\u{302}",
                    Accent::Mark("\u{2DC}") => "\u{303}",
                    Accent::Mark("\u{2D9}") => "\u{307}",
                    Accent::Mark("\u{A8}") => "\u{308}",
                    Accent::Mark("\u{B4}") => "\u{301}",
                    Accent::Mark("`") => "\u{300}",
                    Accent::Mark("\u{2D8}") => "\u{306}",
                    Accent::Mark("\u{2C7}") => "\u{30C}",
                    Accent::Mark(_) | Accent::Over => "\u{305}",
                    Accent::Under | Accent::Arrow => "\u{332}",
                };
                // The mark over each character it covers: written after each of them, in the
                // runs of the body alone (a run of the text before is not marked).
                let mut inner = Out::default();
                inner.list(body);
                for (text, face) in inner.runs {
                    // Built for the marked run: each character and its mark.
                    let mut marked = String::with_capacity(text.len() * 2);
                    for c in text.chars() {
                        marked.push(c);
                        if !c.is_whitespace() {
                            marked.push_str(mark);
                        }
                    }
                    self.push(&marked, face);
                }
            }
            Node::Brace { body, note, over } => {
                self.list(body);
                if let Some(note) = note {
                    self.script(note, *over);
                }
            }
            Node::Stack { over, base, under } => {
                self.list(base);
                if let Some(under) = under {
                    self.script(under, false);
                }
                if let Some(over) = over {
                    self.script(over, true);
                }
            }
            Node::Table { rows, kind } => {
                let (open, close) = match kind {
                    TableKind::Matrix(l, r) => (delimiter(*l), delimiter(*r)),
                    TableKind::Cases => ("{", ""),
                    _ => ("", ""),
                };
                self.upright(open);
                for (r, row) in rows.iter().enumerate() {
                    if r > 0 {
                        self.upright("; ");
                    }
                    for (c, cell) in row.iter().enumerate() {
                        if c > 0 && !matches!(kind, TableKind::Aligned) {
                            self.upright(", ");
                        }
                        self.list(cell);
                    }
                }
                self.upright(close);
            }
            Node::Space(ems) if *ems >= 0.2 => self.upright(" "),
            Node::Space(ems) if *ems > 0.0 => self.upright("\u{2009}"),
            Node::Space(_) | Node::Restyle(_) => {}
        }
    }

    /// A script: in the small characters of Unicode if each has one, else `^(…)` or `_(…)`.
    fn script(&mut self, nodes: &[Node], up: bool) {
        let mut inner = Out::default();
        inner.list(nodes);
        let text: String = inner.runs.iter().map(|(t, _)| t.as_str()).collect();
        // Built for the script's text: a few characters.
        let small: Option<String> = text
            .chars()
            .filter(|c| *c != ' ')
            .map(|c| if up { superscript(c) } else { subscript(c) })
            .collect();
        match small {
            Some(small) if !small.is_empty() => self.upright(&small),
            _ => {
                self.upright(if up { "^" } else { "_" });
                let one = text.chars().count() == 1;
                if !one {
                    self.upright("(");
                }
                for (text, face) in inner.runs {
                    self.push(&text, face);
                }
                if !one {
                    self.upright(")");
                }
            }
        }
    }
}

/// A delimiter's character.
pub(super) fn delimiter(d: Delim) -> &'static str {
    match d {
        Delim::Paren(true) => "(",
        Delim::Paren(false) => ")",
        Delim::Bracket(true) => "[",
        Delim::Bracket(false) => "]",
        Delim::Brace(true) => "{",
        Delim::Brace(false) => "}",
        Delim::Angle(true) => "\u{27E8}",
        Delim::Angle(false) => "\u{27E9}",
        Delim::Floor(true) => "\u{230A}",
        Delim::Floor(false) => "\u{230B}",
        Delim::Ceil(true) => "\u{2308}",
        Delim::Ceil(false) => "\u{2309}",
        Delim::Bar => "|",
        Delim::DoubleBar => "\u{2016}",
        Delim::Slash => "/",
        Delim::Nothing => "",
    }
}

/// A character's superscript form, where Unicode has one.
fn superscript(c: char) -> Option<char> {
    let found = match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '\u{2212}' | '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'c' => 'ᶜ',
        'd' => 'ᵈ',
        'e' => 'ᵉ',
        'f' => 'ᶠ',
        'g' => 'ᵍ',
        'h' => 'ʰ',
        'i' => 'ⁱ',
        'j' => 'ʲ',
        'k' => 'ᵏ',
        'l' => 'ˡ',
        'm' => 'ᵐ',
        'n' => 'ⁿ',
        'o' => 'ᵒ',
        'p' => 'ᵖ',
        'r' => 'ʳ',
        's' => 'ˢ',
        't' => 'ᵗ',
        'u' => 'ᵘ',
        'v' => 'ᵛ',
        'w' => 'ʷ',
        'x' => 'ˣ',
        'y' => 'ʸ',
        'z' => 'ᶻ',
        'A' => 'ᴬ',
        'B' => 'ᴮ',
        'D' => 'ᴰ',
        'E' => 'ᴱ',
        'G' => 'ᴳ',
        'H' => 'ᴴ',
        'I' => 'ᴵ',
        'J' => 'ᴶ',
        'K' => 'ᴷ',
        'L' => 'ᴸ',
        'M' => 'ᴹ',
        'N' => 'ᴺ',
        'O' => 'ᴼ',
        'P' => 'ᴾ',
        'R' => 'ᴿ',
        'T' => 'ᵀ',
        'U' => 'ᵁ',
        'V' => 'ⱽ',
        'W' => 'ᵂ',
        'α' => 'ᵅ',
        'β' => 'ᵝ',
        'γ' => 'ᵞ',
        'δ' => 'ᵟ',
        'θ' => 'ᶿ',
        'φ' | 'ϕ' => 'ᵠ',
        'χ' => 'ᵡ',
        '\u{2032}' => '\u{2032}',
        _ => return None,
    };
    Some(found)
}

/// A character's subscript form, where Unicode has one.
fn subscript(c: char) -> Option<char> {
    let found = match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '\u{2212}' | '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'h' => 'ₕ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        'β' => 'ᵦ',
        'γ' => 'ᵧ',
        'ρ' => 'ᵨ',
        'φ' | 'ϕ' => 'ᵩ',
        'χ' => 'ᵪ',
        _ => return None,
    };
    Some(found)
}
