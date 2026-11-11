//! The commands of a formula (`\frac`, `\left`, `\text`, environments), read.

use super::{End, Parser};
use crate::markdown::math::symbols;
use crate::markdown::math::{Alphabet, Class, Delim, Face, Family, Limits, Node, Style, TableKind};

impl Parser<'_> {
    /// A command, its backslash taken.
    pub(super) fn backslash(&mut self) -> Option<Option<Node>> {
        // Owned: the name outlives the borrow of the source while its arguments are read.
        let name = self.command()?.to_string();
        let name = name.as_str();
        let atom = |text: &str, class, face| Node::Atom {
            // Owned: the tree outlives the source.
            text: text.to_string(),
            class,
            face,
        };
        let node = match name {
            "," | "thinspace" => Node::Space(3.0 / 18.0),
            ":" | ">" | "medspace" => Node::Space(4.0 / 18.0),
            ";" | "thickspace" => Node::Space(5.0 / 18.0),
            "!" | "negthinspace" => Node::Space(-3.0 / 18.0),
            " " => Node::Space(0.33),
            "quad" => Node::Space(1.0),
            "qquad" => Node::Space(2.0),
            "displaystyle" => Node::Restyle(Style::Display),
            "textstyle" => Node::Restyle(Style::Text),
            "scriptstyle" => Node::Restyle(Style::Script),
            "scriptscriptstyle" => Node::Restyle(Style::ScriptScript),
            // Numbers and labels of equations, and what only spaces or colours: nothing drawn.
            "label" | "tag" | "color" => {
                self.text()?;
                return Some(None);
            }
            "nonumber" | "notag" | "limits" | "nolimits" => return Some(None),
            "textcolor" => {
                self.text()?;
                return Some(Some(Node::Group(self.group()?)));
            }
            "frac" | "dfrac" | "tfrac" | "cfrac" | "binom" | "dbinom" | "tbinom" => {
                let num = self.argument()?;
                let den = self.argument()?;
                let style = match name {
                    "dfrac" | "cfrac" | "dbinom" => Some(Style::Display),
                    "tfrac" | "tbinom" => Some(Style::Text),
                    _ => None,
                };
                let binom = name.ends_with("binom");
                let frac = Node::Frac {
                    num,
                    den,
                    rule: !binom,
                    style,
                };
                if binom {
                    Node::Delimited {
                        left: Delim::Paren(true),
                        // The tree owns its parts.
                        body: vec![frac],
                        right: Delim::Paren(false),
                    }
                } else {
                    frac
                }
            }
            "sqrt" => {
                let index = self.optional()?;
                let body = self.argument()?;
                Node::Sqrt { index, body }
            }
            "left" => {
                self.skip_space();
                let left = self.delimiter()?;
                let body = self.list(End::Right)?;
                self.at += "\\right".len();
                self.skip_space();
                let right = self.delimiter()?;
                Node::Delimited { left, body, right }
            }
            "middle" => {
                self.skip_space();
                let delim = self.delimiter()?;
                Node::Sized {
                    delim,
                    ems: 1.2,
                    class: Class::Rel,
                }
            }
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "Bigl" | "biggl" | "Biggl" | "bigr"
            | "Bigr" | "biggr" | "Biggr" | "bigm" | "Bigm" | "biggm" | "Biggm" => {
                self.skip_space();
                let delim = self.delimiter()?;
                let ems = match name.trim_end_matches(['l', 'r', 'm']) {
                    "big" => 1.2,
                    "Big" => 1.8,
                    "bigg" => 2.4,
                    _ => 3.0,
                };
                let class = match name.chars().last() {
                    Some('l') => Class::Open,
                    Some('r') => Class::Close,
                    Some('m') => Class::Rel,
                    _ => Class::Ord,
                };
                Node::Sized { delim, ems, class }
            }
            "text" | "textrm" | "textnormal" | "mbox" | "textup" | "hbox" => Node::Text {
                text: self.text()?,
                face: Face::default(),
            },
            "textit" | "emph" => Node::Text {
                text: self.text()?,
                face: Face {
                    italic: true,
                    ..Face::default()
                },
            },
            "textbf" => Node::Text {
                text: self.text()?,
                face: Face {
                    bold: true,
                    ..Face::default()
                },
            },
            "texttt" => Node::Text {
                text: self.text()?,
                face: Face {
                    family: Family::Mono,
                    ..Face::default()
                },
            },
            "textsf" => Node::Text {
                text: self.text()?,
                face: Face {
                    family: Family::Sans,
                    ..Face::default()
                },
            },
            "operatorname" => {
                let star = self.peek() == Some('*');
                if star {
                    self.bump();
                }
                Node::Function {
                    name: self.text()?,
                    limits: if star { Limits::Display } else { Limits::Never },
                }
            }
            "mathrm" | "mathup" | "rm" => self.in_face(Face::default(), None)?,
            "mathit" | "it" => self.in_face(
                Face {
                    italic: true,
                    ..Face::default()
                },
                None,
            )?,
            "mathbf" | "bf" => self.in_face(
                Face {
                    bold: true,
                    ..Face::default()
                },
                None,
            )?,
            "boldsymbol" | "bm" => self.in_face(
                Face {
                    bold: true,
                    italic: true,
                    ..Face::default()
                },
                None,
            )?,
            "mathsf" => self.in_face(
                Face {
                    family: Family::Sans,
                    ..Face::default()
                },
                None,
            )?,
            "mathtt" => self.in_face(
                Face {
                    family: Family::Mono,
                    ..Face::default()
                },
                None,
            )?,
            "mathbb" => self.in_face(Face::default(), Some(Alphabet::DoubleStruck))?,
            "mathcal" | "mathscr" => self.in_face(Face::default(), Some(Alphabet::Script))?,
            "mathfrak" => self.in_face(Face::default(), Some(Alphabet::Fraktur))?,
            "overbrace" | "underbrace" => {
                let over = name == "overbrace";
                let body = self.argument()?;
                self.skip_space();
                let mark = if over { '^' } else { '_' };
                let note = if self.peek() == Some(mark) {
                    self.bump();
                    Some(self.argument()?)
                } else {
                    None
                };
                Node::Brace { over, body, note }
            }
            "overset" | "stackrel" => {
                let over = self.argument()?;
                let base = self.argument()?;
                Node::Stack {
                    over: Some(over),
                    base,
                    under: None,
                }
            }
            "underset" => {
                let under = self.argument()?;
                let base = self.argument()?;
                Node::Stack {
                    over: None,
                    base,
                    under: Some(under),
                }
            }
            "boxed" | "fbox" => Node::Boxed(self.argument()?),
            // An arrow that carries words over it.
            "xrightarrow" | "xleftarrow" => {
                let under = self.optional()?;
                let over = self.argument()?;
                let (arrow, _) = symbols::symbol(if name == "xrightarrow" {
                    "longrightarrow"
                } else {
                    "longleftarrow"
                })?;
                Node::Stack {
                    over: Some(over),
                    // The tree owns its parts.
                    base: vec![atom(arrow, Class::Rel, Face::default())],
                    under,
                }
            }
            "hline" | "hdashline" => return Some(None),
            "not" => {
                // A relation struck through: its own character where there is one.
                self.skip_space();
                let next = self.atom()??;
                let Node::Atom { text, class, face } = next else {
                    return None;
                };
                // Owned: the tree outlives the source.
                let text = match text.as_str() {
                    "=" => "\u{2260}".to_string(),
                    "<" => "\u{226E}".to_string(),
                    ">" => "\u{226F}".to_string(),
                    "\u{2208}" => "\u{2209}".to_string(),
                    "\u{2264}" => "\u{2270}".to_string(),
                    "\u{2265}" => "\u{2271}".to_string(),
                    "\u{2261}" => "\u{2262}".to_string(),
                    "\u{2282}" => "\u{2284}".to_string(),
                    "\u{2286}" => "\u{2288}".to_string(),
                    // Struck through by the combining long solidus, on its own character.
                    other => format!("{other}\u{338}"),
                };
                Node::Atom { text, class, face }
            }
            "begin" => return self.environment().map(Some),
            "pmod" => {
                let body = self.argument()?;
                // The tree owns its parts: the word, its space, then the argument.
                let mut inner = vec![atom("mod", Class::Op, Face::default()), Node::Space(0.33)];
                inner.extend(body);
                Node::Group(vec![
                    Node::Space(0.5),
                    Node::Delimited {
                        left: Delim::Paren(true),
                        body: inner,
                        right: Delim::Paren(false),
                    },
                ])
            }
            _ => {
                if let Some(accent) = symbols::accent(name) {
                    let body = self.argument()?;
                    Node::Accent { accent, body }
                } else if let Some((text, limits)) = symbols::big_operator(name) {
                    let limits = self.limits(if limits {
                        Limits::Display
                    } else {
                        Limits::Never
                    });
                    Node::BigOp { text, limits }
                } else if let Some(limits) = symbols::function(name) {
                    let limits = self.limits(if limits {
                        Limits::Display
                    } else {
                        Limits::Never
                    });
                    Node::Function {
                        // Owned: the tree outlives the source.
                        name: symbols::function_text(name).to_string(),
                        limits,
                    }
                } else if let Some((text, class)) = symbols::symbol(name) {
                    let face = match (class, self.face) {
                        (Class::Var, None) => Face {
                            italic: true,
                            ..Face::default()
                        },
                        (Class::Var, Some(face)) => face,
                        _ => Face::default(),
                    };
                    atom(text, class, face)
                } else {
                    return None;
                }
            }
        };
        Some(Some(node))
    }

    /// `\limits` or `\nolimits` right after an operator, else `default`.
    pub(super) fn limits(&mut self, default: Limits) -> Limits {
        let rest = self.src[self.at..].trim_start();
        let skipped = self.src.len() - self.at - rest.len();
        for (word, limits) in [("\\nolimits", Limits::Never), ("\\limits", Limits::Always)] {
            if rest.starts_with(word)
                && !rest[word.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
            {
                self.at += skipped + word.len();
                return limits;
            }
        }
        default
    }

    /// An argument read with letters in `face` (and `alphabet`), as a group.
    pub(super) fn in_face(&mut self, face: Face, alphabet: Option<Alphabet>) -> Option<Node> {
        let (before, before_alphabet) = (self.face, self.alphabet);
        self.face = Some(face);
        self.alphabet = alphabet;
        let body = self.argument();
        self.face = before;
        self.alphabet = before_alphabet;
        Some(Node::Group(body?))
    }

    /// A delimiter after `\left`, `\right`, `\big`.
    pub(super) fn delimiter(&mut self) -> Option<Delim> {
        match self.bump()? {
            '\\' => {
                let name = self.command()?;
                let name = match name {
                    "{" => "{",
                    "}" => "}",
                    "|" => "Vert",
                    other => other,
                };
                symbols::delimiter(name)
            }
            c => {
                let mut buf = [0u8; 4];
                symbols::delimiter(c.encode_utf8(&mut buf))
            }
        }
    }

    /// `\begin{name}` read up to its `\end{name}`.
    pub(super) fn environment(&mut self) -> Option<Node> {
        let name = self.braced_word()?;
        let kind = match name.as_str() {
            "matrix" | "smallmatrix" | "array" => TableKind::Matrix(Delim::Nothing, Delim::Nothing),
            "pmatrix" => TableKind::Matrix(Delim::Paren(true), Delim::Paren(false)),
            "bmatrix" => TableKind::Matrix(Delim::Bracket(true), Delim::Bracket(false)),
            "Bmatrix" => TableKind::Matrix(Delim::Brace(true), Delim::Brace(false)),
            "vmatrix" => TableKind::Matrix(Delim::Bar, Delim::Bar),
            "Vmatrix" => TableKind::Matrix(Delim::DoubleBar, Delim::DoubleBar),
            "cases" | "dcases" => TableKind::Cases,
            "aligned" | "align" | "align*" | "alignat" | "alignat*" | "split" | "eqnarray"
            | "eqnarray*" | "flalign" | "flalign*" => TableKind::Aligned,
            "gathered" | "gather" | "gather*" | "equation" | "equation*" | "multline"
            | "multline*" => TableKind::Gathered,
            _ => return None,
        };
        // The columns of an array, or the count of an alignat: not needed to draw it.
        if matches!(name.as_str(), "array" | "alignat" | "alignat*") {
            self.braced_word()?;
        }
        let mut rows = self.rows(Some(&name))?;
        // A last row left empty by a closing `\\`.
        if rows.len() > 1
            && rows
                .last()
                .is_some_and(|row| row.iter().all(|cell| cell.is_empty()))
        {
            rows.pop();
        }
        Some(Node::Table { rows, kind })
    }
}
