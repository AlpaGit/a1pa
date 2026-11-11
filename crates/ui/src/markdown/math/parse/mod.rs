//! A formula's TeX read into its tree. Only what is known here is read; anything else (a
//! command of a package, a brace left open) fails the whole formula, which is then shown as
//! written.

mod commands;

use super::symbols;
use super::{Alphabet, Class, Face, Node, TableKind};

/// The formula `source`, read; `None` when any part of it is not known here.
pub fn parse(source: &str) -> Option<Vec<Node>> {
    let mut p = Parser {
        src: source,
        at: 0,
        face: None,
        alphabet: None,
        depth: 0,
    };
    let rows = p.rows(None)?;
    if p.at < p.src.len() {
        return None;
    }
    // Lines broken by `\\` outside any environment: centred one under the other.
    Some(match rows.len() {
        1 => rows.into_iter().flatten().flatten().collect(),
        _ => vec![Node::Table {
            rows,
            kind: TableKind::Gathered,
        }],
    })
}

/// What ends a list of nodes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// The end of the formula, or `}`.
    Brace,
    /// `\right`.
    Right,
    /// `]` (an optional argument).
    Bracket,
}

/// How deep groups may nest: deeper, the formula shows as written (no model writes so deep, and
/// a deeper one would exhaust the stack of the window's thread).
const DEEPEST: usize = 64;

struct Parser<'a> {
    src: &'a str,
    at: usize,
    /// The face letters take here (`\mathbf{...}`; None: italic, as a variable), and their
    /// alphabet (`\mathbb{...}`).
    face: Option<Face>,
    alphabet: Option<Alphabet>,
    /// How deep the groups being read nest.
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.at..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    /// The name after a backslash: letters, or one other character.
    fn command(&mut self) -> Option<&str> {
        let start = self.at;
        match self.peek()? {
            c if c.is_ascii_alphabetic() => {
                while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    self.bump();
                }
            }
            _ => {
                self.bump();
            }
        }
        Some(&self.src[start..self.at])
    }

    /// Rows of cells, up to `end`: cells split by `&`, rows by `\\`.
    fn rows(&mut self, end: Option<&str>) -> Option<Vec<Vec<Vec<Node>>>> {
        let mut rows = vec![vec![Vec::new()]];
        loop {
            self.skip_space();
            if let Some(name) = end
                && self.at_command("end")
            {
                self.at += 4;
                let closing = self.braced_word()?;
                return (closing == name).then_some(rows);
            }
            match self.peek() {
                None => return end.is_none().then_some(rows),
                Some('}') => return None,
                Some('&') => {
                    self.bump();
                    rows.last_mut()?.push(Vec::new());
                }
                Some('\\') if self.src[self.at..].starts_with("\\\\") => {
                    self.at += 2;
                    // An optional space after the break (`\\[4pt]`) is not drawn.
                    if self.peek() == Some('[') {
                        self.until(']')?;
                    }
                    rows.push(vec![Vec::new()]);
                }
                Some(_) => {
                    let node = self.piece()?;
                    rows.last_mut()?.last_mut()?.extend(node);
                }
            }
        }
    }

    /// An atom and its scripts; a script with nothing before it (`_2` in `CO$_2$`) on nothing.
    fn piece(&mut self) -> Option<Option<Node>> {
        let node = match self.peek() {
            Some('^' | '_') => None,
            _ => self.atom()?,
        };
        self.scripts(node)
    }

    /// Whether `\name` stands here, the whole name (`\right`, not `\rightarrow`).
    fn at_command(&self, name: &str) -> bool {
        let rest = &self.src[self.at..];
        rest.strip_prefix('\\')
            .and_then(|r| r.strip_prefix(name))
            .is_some_and(|after| !after.starts_with(|c: char| c.is_ascii_alphabetic()))
    }

    /// Nodes up to `end` (not taken).
    fn list(&mut self, end: End) -> Option<Vec<Node>> {
        let mut out = Vec::new();
        loop {
            self.skip_space();
            match self.peek() {
                None => return (end == End::Brace).then_some(out),
                Some('}') if end == End::Brace => return Some(out),
                Some(']') if end == End::Bracket => return Some(out),
                Some('\\') if end == End::Right && self.at_command("right") => {
                    return Some(out);
                }
                Some('&') => return None,
                Some('\\') if self.src[self.at..].starts_with("\\\\") => return None,
                Some(_) => {
                    let node = self.piece()?;
                    out.extend(node);
                }
            }
        }
    }

    /// A group in braces, as a list.
    fn group(&mut self) -> Option<Vec<Node>> {
        self.skip_space();
        if self.peek() != Some('{') {
            return None;
        }
        self.bump();
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let list = self.list(End::Brace);
        self.depth -= 1;
        let list = list?;
        (self.bump() == Some('}')).then_some(list)
    }

    /// An argument: a group, a single digit (`\frac12`), or a single atom.
    fn argument(&mut self) -> Option<Vec<Node>> {
        self.skip_space();
        match self.peek()? {
            '{' => self.group(),
            '}' | '&' | '^' | '_' => None,
            c if c.is_ascii_digit() => {
                self.bump();
                Some(vec![Node::Atom {
                    // Owned: the tree outlives the source.
                    text: c.to_string(),
                    class: Class::Ord,
                    face: Face::default(),
                }])
            }
            // An atom as a list of one, or none (a command that draws nothing).
            _ => Some(self.atom()?.into_iter().collect()),
        }
    }

    /// An optional argument in brackets (`\sqrt[3]{x}`).
    fn optional(&mut self) -> Option<Option<Vec<Node>>> {
        self.skip_space();
        if self.peek() != Some('[') {
            return Some(None);
        }
        self.bump();
        let list = self.list(End::Bracket)?;
        (self.bump() == Some(']')).then_some(Some(list))
    }

    /// The text up to `stop`, taken with it.
    fn until(&mut self, stop: char) -> Option<&str> {
        let start = self.at;
        let len = self.src[start..].find(stop)?;
        self.at = start + len + stop.len_utf8();
        Some(&self.src[start..start + len])
    }

    /// A word in braces (`{pmatrix}`).
    fn braced_word(&mut self) -> Option<String> {
        self.skip_space();
        if self.bump()? != '{' {
            return None;
        }
        // Owned: an environment's name, a few letters, compared once.
        Some(self.until('}')?.trim().to_string())
    }

    /// Text in braces, as written (`\text{if } x`), its own braces and escapes read.
    fn text(&mut self) -> Option<String> {
        self.skip_space();
        if self.bump()? != '{' {
            return None;
        }
        // Built as read: the words of a `\text`.
        let mut out = String::new();
        let mut depth = 0usize;
        loop {
            match self.bump()? {
                '}' if depth == 0 => return Some(out),
                '}' => depth -= 1,
                '{' => depth += 1,
                '\\' => match self.bump()? {
                    c @ ('{' | '}' | '$' | '%' | '&' | '#' | '_' | ' ') => out.push(c),
                    '\\' => out.push(' '),
                    // Spaces of math written in a name (`\operatorname{arg\,max}`).
                    ',' | ':' | ';' => out.push('\u{2009}'),
                    _ => return None,
                },
                '~' => out.push('\u{A0}'),
                c => out.push(c),
            }
        }
    }

    /// `^` and `_` after a node, and primes, gathered on it.
    fn scripts(&mut self, base: Option<Node>) -> Option<Option<Node>> {
        let mut sub = None;
        let mut sup: Option<Vec<Node>> = None;
        // Primes, set after the base at its size (the character already sits high).
        let mut primes = 0usize;
        loop {
            self.skip_space();
            match self.peek() {
                Some('^') if sup.is_none() => {
                    self.bump();
                    sup = Some(self.argument()?);
                }
                Some('_') if sub.is_none() => {
                    self.bump();
                    sub = Some(self.argument()?);
                }
                Some('\'') if sub.is_none() && sup.is_none() => {
                    self.bump();
                    primes += 1;
                }
                // A prime after a script (`x_1'`) goes up with the superscript.
                Some('\'') => {
                    self.bump();
                    sup.get_or_insert_with(Vec::new).push(Node::Atom {
                        // Owned: the tree outlives the source.
                        text: symbols::symbol("prime")?.0.to_string(),
                        class: Class::Ord,
                        face: Face::default(),
                    });
                }
                Some('^' | '_') => return None,
                _ => break,
            }
        }
        let base = match primes {
            0 => base,
            n => {
                let prime = Node::Atom {
                    // Owned: the tree outlives the source.
                    text: symbols::symbol("prime")?.0.repeat(n),
                    class: Class::Ord,
                    face: Face::default(),
                };
                // The tree owns its parts: the base, then its primes.
                Some(Node::Group(base.into_iter().chain([prime]).collect()))
            }
        };
        if sub.is_none() && sup.is_none() {
            return Some(base);
        }
        // A script on nothing (`^2` alone) hangs on an empty group.
        let base = Box::new(base.unwrap_or(Node::Group(Vec::new())));
        Some(Some(Node::Scripts { base, sub, sup }))
    }

    /// A letter in the face and alphabet in force.
    fn letter(&self, c: char) -> Node {
        let c = match self.alphabet {
            Some(alphabet) => symbols::alphabet(alphabet, c),
            None => c,
        };
        // Owned: the tree outlives the source; a letter each.
        let text = c.to_string();
        match self.face {
            None => Node::Atom {
                text,
                class: Class::Var,
                face: Face {
                    italic: true,
                    ..Face::default()
                },
            },
            Some(face) => Node::Atom {
                text,
                class: Class::Ord,
                face,
            },
        }
    }

    /// One piece of a formula, before its scripts; `None` inside for what draws nothing (a
    /// command that only changes what follows).
    fn atom(&mut self) -> Option<Option<Node>> {
        let c = self.peek()?;
        let upright = |text: &str, class| Node::Atom {
            // Owned: the tree outlives the source it was read from.
            text: text.to_string(),
            class,
            face: Face::default(),
        };
        let node = match c {
            '{' => Node::Group(self.group()?),
            '\\' => {
                self.bump();
                return self.backslash();
            }
            '0'..='9' | '.' => {
                // A number, whole: its digits and its decimal point.
                let start = self.at;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.bump();
                }
                let digits = &self.src[start..self.at];
                // Owned: the tree outlives the source.
                let text: String = match self.alphabet {
                    Some(a) => digits.chars().map(|c| symbols::alphabet(a, c)).collect(),
                    None => digits.to_string(),
                };
                Node::Atom {
                    text,
                    class: Class::Ord,
                    face: Face {
                        italic: false,
                        ..self.face.unwrap_or_default()
                    },
                }
            }
            c if c.is_alphabetic() => {
                self.bump();
                self.letter(c)
            }
            '}' | '&' | '^' | '_' => return None,
            '$' | '#' | '%' => return None,
            _ => {
                self.bump();
                let (text, class) = match c {
                    '+' => ("+", Class::Bin),
                    '-' => ("\u{2212}", Class::Bin),
                    '*' => ("\u{2217}", Class::Bin),
                    '=' | '<' | '>' | ':' => (&self.src[self.at - 1..self.at], Class::Rel),
                    ',' | ';' => (&self.src[self.at - 1..self.at], Class::Punct),
                    '(' | '[' => (&self.src[self.at - 1..self.at], Class::Open),
                    ')' | ']' | '!' | '?' => (&self.src[self.at - 1..self.at], Class::Close),
                    '~' => return Some(Some(Node::Space(0.33))),
                    // Signs typed as they are, spaced as their commands are.
                    '\u{2264}' | '\u{2265}' | '\u{2260}' | '\u{2248}' | '\u{2261}' | '\u{2208}'
                    | '\u{2209}' | '\u{2282}' | '\u{2286}' | '\u{221D}' | '\u{223C}' => {
                        (&self.src[self.at - c.len_utf8()..self.at], Class::Rel)
                    }
                    '\u{D7}' | '\u{F7}' | '\u{B1}' | '\u{2213}' | '\u{2212}' | '\u{2218}'
                    | '\u{222A}' | '\u{2229}' => {
                        (&self.src[self.at - c.len_utf8()..self.at], Class::Bin)
                    }
                    _ => (&self.src[self.at - c.len_utf8()..self.at], Class::Ord),
                };
                upright(text, class)
            }
        };
        Some(Some(node))
    }
}
