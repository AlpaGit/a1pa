//! A formula set in boxes, the way TeX sets one, in pixels: each piece placed from its
//! baseline, what it draws listed (text, rules, drawn delimiters). Pure: the widths of text come
//! from a `Measure`, so that it is tested without a window. The structures (fractions, roots,
//! delimiters, tables) are set in `parts`.

mod parts;

use super::plain::classes;
use super::{Class, Delim, Face, Family, Limits, Node, Style};

/// The width of some text set in a face at a size, in pixels.
pub trait Measure {
    fn width(&mut self, text: &str, face: Face, size: f32) -> f32;
}

/// What a formula draws, from the start of its baseline (y grows downwards).
#[derive(Debug, PartialEq)]
pub enum Item {
    /// Text, its baseline starting at (x, y).
    Text {
        x: f32,
        y: f32,
        text: String,
        face: Face,
        size: f32,
    },
    /// A filled rectangle (a fraction's rule, a root's bar).
    Rule { x: f32, y: f32, w: f32, h: f32 },
    /// A shape drawn with a stroke in the box from (x, y), w wide and h tall.
    Shape {
        shape: Shape,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        stroke: f32,
    },
}

/// What is drawn by strokes rather than by a character: it grows with what it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Delim(Delim),
    Radical,
    /// A horizontal brace, over (`true`) or under what it holds.
    Brace(bool),
    Arrow,
    Frame,
}

/// A part of a formula set: its width, how far it reaches above and below its baseline, and what
/// it draws.
#[derive(Debug, Default, PartialEq)]
pub struct Laid {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub items: Vec<Item>,
}

impl Laid {
    /// `other`'s items moved by (dx, dy), added to these.
    fn place(&mut self, other: Laid, dx: f32, dy: f32) {
        self.items
            .extend(other.items.into_iter().map(|item| moved(item, dx, dy)));
    }
}

fn moved(item: Item, dx: f32, dy: f32) -> Item {
    match item {
        Item::Text {
            x,
            y,
            text,
            face,
            size,
        } => Item::Text {
            x: x + dx,
            y: y + dy,
            text,
            face,
            size,
        },
        Item::Rule { x, y, w, h } => Item::Rule {
            x: x + dx,
            y: y + dy,
            w,
            h,
        },
        Item::Shape {
            shape,
            x,
            y,
            w,
            h,
            stroke,
        } => Item::Shape {
            shape,
            x: x + dx,
            y: y + dy,
            w,
            h,
            stroke,
        },
    }
}

/// The math axis, where fractions' rules and the middle of delimiters sit, in ems above the
/// baseline.
const AXIS: f32 = 0.25;
/// Where a big operator's character has its middle, in ems of its own size above its baseline.
const OP_MIDDLE: f32 = 0.3;

/// The formula `nodes` set at `size` pixels, a display (`true`) or a part of a line.
pub fn lay(nodes: &[Node], size: f32, display: bool, measure: &mut dyn Measure) -> Laid {
    let style = if display { Style::Display } else { Style::Text };
    Setter {
        base: size,
        measure,
    }
    .list(nodes, style)
}

struct Setter<'a> {
    base: f32,
    measure: &'a mut dyn Measure,
}

fn script_of(style: Style) -> Style {
    match style {
        Style::Display | Style::Text => Style::Script,
        _ => Style::ScriptScript,
    }
}

fn frac_inner(style: Style) -> Style {
    match style {
        Style::Display => Style::Text,
        Style::Text => Style::Script,
        _ => Style::ScriptScript,
    }
}

/// The space between two classes, in eighteenths of an em (TeX's table); none in the scripts for
/// the medium and thick ones.
fn space_between(left: Class, right: Class, style: Style) -> f32 {
    use Class::*;
    let norm = |c: Class| if c == Var { Ord } else { c };
    let (l, r) = (norm(left), norm(right));
    let script = style >= Style::Script;
    let (mu, always) = match (l, r) {
        (Ord, Op) | (Op, Ord) | (Op, Op) | (Close, Op) | (Inner, Op) => (3.0, true),
        (Ord, Bin) | (Bin, _) | (Close, Bin) | (Inner, Bin) | (_, Bin) => (4.0, false),
        (Rel, Rel) | (Rel, Close) | (Rel, Punct) | (Open, Rel) => (0.0, true),
        (Punct, _) => (3.0, false),
        (_, Rel) | (Rel, _) => (5.0, false),
        (Ord, Inner)
        | (Op, Inner)
        | (Close, Inner)
        | (Inner, Ord)
        | (Inner, Open)
        | (Inner, Inner)
        | (Inner, Punct) => (3.0, false),
        _ => (0.0, true),
    };
    if !always && script { 0.0 } else { mu / 18.0 }
}

/// Text that reaches below the baseline: its descent, in ems.
fn descent_of(text: &str) -> f32 {
    let deep = text.chars().any(|c| {
        matches!(
            c,
            'g' | 'j'
                | 'p'
                | 'q'
                | 'y'
                | ','
                | ';'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '|'
                | '/'
                | 'Q'
                | 'J'
        ) || matches!(
            c,
            '\u{3B2}'
                | '\u{3B3}'
                | '\u{3B6}'
                | '\u{3B7}'
                | '\u{3BC}'
                | '\u{3BE}'
                | '\u{3C1}'
                | '\u{3C6}'
                | '\u{3C7}'
                | '\u{3C8}'
                | '\u{3D5}'
                | '\u{222B}'
        )
    });
    if deep { 0.24 } else { 0.02 }
}

impl Setter<'_> {
    fn size(&self, style: Style) -> f32 {
        self.base
            * match style {
                Style::Display | Style::Text => 1.0,
                Style::Script => 0.7,
                Style::ScriptScript => 0.55,
            }
    }

    /// The thickness of a rule at a style.
    fn rule(&self, style: Style) -> f32 {
        (self.size(style) * 0.055).max(1.0)
    }

    fn text(&mut self, text: &str, face: Face, size: f32) -> Laid {
        // A variable in the formula's family: its letters of mathematics, italic by design, on
        // every system (one that makes no italic of a single-face family draws them right too).
        // How deep it reaches, read on the letters as written (`g`, `y`).
        let deep = descent_of(text) * size;
        let lettered = (face.italic && !face.bold && face.family == Family::Math)
            .then(|| text.chars().map(math_italic).collect::<Option<String>>())
            .flatten();
        let (text, face) = match lettered {
            Some(letters) => (
                letters,
                Face {
                    italic: false,
                    ..face
                },
            ),
            // Owned: the items outlive the tree they are set from.
            None => (text.to_string(), face),
        };
        let width = self.measure.width(&text, face, size);
        Laid {
            width,
            ascent: 0.72 * size,
            descent: deep,
            // The part's one item, owned by the formula's drawing.
            items: vec![Item::Text {
                x: 0.0,
                y: 0.0,
                text,
                face,
                size,
            }],
        }
    }

    /// A list, side by side, spaced by class.
    fn list(&mut self, nodes: &[Node], style: Style) -> Laid {
        self.list_after(nodes, style, None)
    }

    /// A list spaced as if `before` stood before it (an aligned `&=` keeps its left space).
    fn list_after(&mut self, nodes: &[Node], style: Style, before: Option<Class>) -> Laid {
        let mut style = style;
        let classes = classes(nodes);
        let mut out = Laid::default();
        let mut before = before;
        // The piece before leans right (an italic letter): what is upright after it keeps clear
        // of its top (`f(x)`, `k!`).
        let mut leaning = false;
        for (node, class) in nodes.iter().zip(classes) {
            if let Node::Restyle(s) = node {
                style = *s;
                continue;
            }
            let quiet = matches!(node, Node::Space(_));
            if let (Some(left), false) = (before, quiet) {
                out.width += space_between(left, class, style) * self.size(style);
            }
            let italic = matches!(node, Node::Atom { face, .. } if face.italic);
            if leaning && !italic && !quiet {
                out.width += 0.08 * self.size(style);
            }
            if !quiet {
                leaning = italic;
            }
            let laid = self.node(node, style);
            out.ascent = out.ascent.max(laid.ascent);
            out.descent = out.descent.max(laid.descent);
            let x = out.width;
            out.width += laid.width;
            out.place(laid, x, 0.0);
            if !quiet {
                before = Some(class);
            }
        }
        out
    }

    fn node(&mut self, node: &Node, style: Style) -> Laid {
        let size = self.size(style);
        match node {
            Node::Atom { text, face, .. } | Node::Text { text, face } => {
                self.text(text, *face, size)
            }
            Node::Group(nodes) => self.list(nodes, style),
            Node::Scripts { base, sub, sup } => self.scripts(base, sub, sup, style),
            Node::Frac {
                num,
                den,
                rule,
                style: own,
            } => self.frac(num, den, *rule, own.unwrap_or(style)),
            Node::Sqrt { index, body } => self.sqrt(index.as_deref(), body, style),
            Node::Delimited { left, body, right } => {
                let body = self.list(body, style);
                self.delimited(*left, body, *right, style)
            }
            Node::Sized { delim, ems, .. } => {
                let total = ems * size;
                self.delimiter(*delim, total, style)
            }
            Node::BigOp { text, .. } => self.big_op(text, style),
            Node::Function { name, .. } => self.text(name, Face::default(), size),
            Node::Accent { accent, body } => self.accent(*accent, body, style),
            Node::Brace { over, body, note } => self.brace(*over, body, note.as_deref(), style),
            Node::Stack { over, base, under } => {
                let base = self.list(base, style);
                self.stack(base, over.as_deref(), under.as_deref(), style)
            }
            Node::Table { rows, kind } => self.table(rows, *kind, style),
            Node::Space(ems) => Laid {
                width: ems * size,
                ..Laid::default()
            },
            Node::Restyle(_) => Laid::default(),
            Node::Boxed(nodes) => {
                let body = self.list(nodes, style);
                let pad = 0.2 * size;
                let stroke = self.rule(style);
                let mut out = Laid {
                    width: body.width + 2.0 * pad,
                    ascent: body.ascent + pad,
                    descent: body.descent + pad,
                    items: Vec::new(),
                };
                out.items.push(Item::Shape {
                    shape: Shape::Frame,
                    x: 0.0,
                    y: -out.ascent,
                    w: out.width,
                    h: out.ascent + out.descent,
                    stroke,
                });
                out.place(body, pad, 0.0);
                out
            }
        }
    }

    /// Whether a base's scripts go above and below it here.
    fn limits_over(base: &Node, style: Style) -> bool {
        let limits = match base {
            Node::BigOp { limits, .. } | Node::Function { limits, .. } => *limits,
            _ => return false,
        };
        match limits {
            Limits::Always => true,
            Limits::Display => style == Style::Display,
            Limits::Never => false,
        }
    }

    fn scripts(
        &mut self,
        base: &Node,
        sub: &Option<Vec<Node>>,
        sup: &Option<Vec<Node>>,
        style: Style,
    ) -> Laid {
        let size = self.size(style);
        let laid_base = self.node(base, style);
        let small = script_of(style);
        let sub = sub.as_ref().map(|s| self.list(s, small));
        let sup = sup.as_ref().map(|s| self.list(s, small));
        if Self::limits_over(base, style) {
            return self.stack_laid(laid_base, sup, sub, style);
        }
        let italic = matches!(base, Node::Atom { face, .. } if face.italic);
        let lean = if italic { 0.06 * size } else { 0.0 };
        let mut up = (0.42 * size).max(laid_base.ascent - 0.3 * size);
        let mut down = match sup {
            Some(_) => 0.26 * size,
            None => 0.18 * size,
        }
        .max(laid_base.descent + 0.05 * size);
        // Room between a superscript's bottom and a subscript's top.
        if let (Some(p), Some(b)) = (&sup, &sub) {
            let gap = (up - p.descent) - (b.ascent - down);
            let want = 0.2 * size;
            if gap < want {
                down += want - gap;
            }
            up = up.max(p.descent + 0.25 * size);
        }
        let x = laid_base.width;
        let mut out = Laid {
            width: laid_base.width,
            ascent: laid_base.ascent,
            descent: laid_base.descent,
            items: Vec::new(),
        };
        out.place(laid_base, 0.0, 0.0);
        let mut reach: f32 = 0.0;
        if let Some(p) = sup {
            out.ascent = out.ascent.max(up + p.ascent);
            reach = reach.max(lean + p.width);
            out.place(p, x + lean, -up);
        }
        if let Some(b) = sub {
            out.descent = out.descent.max(down + b.descent);
            reach = reach.max(b.width);
            out.place(b, x, down);
        }
        out.width += reach + 0.04 * size;
        out
    }

    /// `over` and `under` centred above and below `base`.
    fn stack_laid(
        &mut self,
        base: Laid,
        over: Option<Laid>,
        under: Option<Laid>,
        style: Style,
    ) -> Laid {
        let size = self.size(style);
        let gap = 0.12 * size;
        let width = [
            Some(base.width),
            over.as_ref().map(|o| o.width),
            under.as_ref().map(|u| u.width),
        ]
        .into_iter()
        .flatten()
        .fold(0.0, f32::max);
        let mut out = Laid {
            width,
            ascent: base.ascent,
            descent: base.descent,
            items: Vec::new(),
        };
        if let Some(o) = over {
            let y = -(base.ascent + gap + o.descent);
            out.ascent = base.ascent + gap + o.descent + o.ascent;
            let x = (width - o.width) / 2.0;
            out.place(o, x, y);
        }
        if let Some(u) = under {
            let y = base.descent + gap + u.ascent;
            out.descent = base.descent + gap + u.ascent + u.descent;
            let x = (width - u.width) / 2.0;
            out.place(u, x, y);
        }
        let x = (width - base.width) / 2.0;
        out.place(base, x, 0.0);
        out
    }

    fn stack(
        &mut self,
        base: Laid,
        over: Option<&[Node]>,
        under: Option<&[Node]>,
        style: Style,
    ) -> Laid {
        let small = script_of(style);
        let over = over.map(|o| self.list(o, small));
        let under = under.map(|u| self.list(u, small));
        self.stack_laid(base, over, under, style)
    }
}

/// A letter's italic of mathematics (`x` as U+1D465), where Unicode has one.
fn math_italic(c: char) -> Option<char> {
    let code = match c {
        // The italic small h is the Planck constant's sign, outside the block.
        'h' => 0x210E,
        'a'..='z' => 0x1D44E + (c as u32 - 'a' as u32),
        'A'..='Z' => 0x1D434 + (c as u32 - 'A' as u32),
        '\u{3B1}'..='\u{3C9}' => 0x1D6FC + (c as u32 - 0x3B1),
        '\u{391}'..='\u{3A9}' => 0x1D6E2 + (c as u32 - 0x391),
        '\u{3F5}' => 0x1D716,
        '\u{3D1}' => 0x1D717,
        '\u{3D5}' => 0x1D719,
        '\u{3F1}' => 0x1D71A,
        '\u{3D6}' => 0x1D71B,
        _ => return None,
    };
    char::from_u32(code)
}
