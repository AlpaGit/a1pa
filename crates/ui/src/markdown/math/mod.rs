//! Formulas written in TeX (`$x^2$`, `$$\frac{a}{b}$$`), drawn natively: read into a tree
//! (`parse`), then set in boxes and drawn (`layout`, `element`) for a formula on its own lines,
//! or written in plain characters inside a line of text (`plain`). What is not read whole (a
//! command unknown here, a brace left open) is shown as written, as code.

mod element;
pub mod layout;
mod parse;
pub mod plain;
pub mod source;
mod symbols;

pub use element::{Fonts, Formula};
pub use parse::parse;

/// How a piece of a formula spaces with its neighbours (TeX's classes of atoms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A letter that stands for a value: set in italic.
    Var,
    /// Anything else that stands alone: a number, a capital Greek letter, a sign.
    Ord,
    /// A big operator or a function's name (`\sum`, `\sin`).
    Op,
    /// A binary operator (`+`, `\times`): a medium space on each side.
    Bin,
    /// A relation (`=`, `\leq`, `\to`): a thick space on each side.
    Rel,
    Open,
    Close,
    /// A comma, a semicolon: a thin space after it.
    Punct,
    /// Dots between terms (`\cdots`).
    Inner,
}

/// The face a piece is set in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub italic: bool,
    pub bold: bool,
    pub family: Family,
}

/// The family of a face: the formula's own, the interface's (`\mathsf`), the code's (`\mathtt`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Family {
    #[default]
    Math,
    Sans,
    Mono,
}

/// The alphabets of mathematics a letter can be drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alphabet {
    DoubleStruck,
    Script,
    Fraktur,
}

/// A delimiter that grows with what it holds (`\left(`), or set at a size (`\big(`). The flag
/// says it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delim {
    Paren(bool),
    Bracket(bool),
    Brace(bool),
    Angle(bool),
    Floor(bool),
    Ceil(bool),
    Bar,
    DoubleBar,
    Slash,
    Nothing,
}

/// What an accent puts over (or under) a part of a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    /// A character set over it (a hat, a tilde, a dot).
    Mark(&'static str),
    /// A line over it (`\bar`, `\overline`).
    Over,
    /// A line under it.
    Under,
    /// An arrow over it (`\vec`), drawn.
    Arrow,
}

/// Where a big operator's limits go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limits {
    /// Above and below it in a display, at its side in a line (`\sum`, `\lim`).
    Display,
    /// Above and below it always (`\limits`).
    Always,
    /// At its side always (`\int`, `\nolimits`).
    Never,
}

/// The style a part of a formula is set in (TeX's display, text, script and scriptscript).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Display,
    Text,
    Script,
    ScriptScript,
}

/// What a table is: plain cells, a system of cases, aligned equations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    /// Cells centred (`matrix`, `pmatrix`), between these delimiters.
    Matrix(Delim, Delim),
    /// Cells to the left, a brace before them (`cases`).
    Cases,
    /// Columns right then left, in pairs (`aligned`).
    Aligned,
    /// One column, centred (`gathered`).
    Gathered,
}

/// A part of a formula.
#[derive(Debug, PartialEq)]
pub enum Node {
    /// Characters of one class in one face: a variable, a number, a sign.
    Atom {
        text: String,
        class: Class,
        face: Face,
    },
    /// Words (`\text{if}`), their spaces kept.
    Text {
        text: String,
        face: Face,
    },
    /// A group (`{a+b}`): one piece, as an ordinary atom.
    Group(Vec<Node>),
    Scripts {
        base: Box<Node>,
        sub: Option<Vec<Node>>,
        sup: Option<Vec<Node>>,
    },
    Frac {
        num: Vec<Node>,
        den: Vec<Node>,
        /// Drawn without its rule (`\binom`).
        rule: bool,
        /// Set in a style of its own (`\dfrac`, `\tfrac`).
        style: Option<Style>,
    },
    Sqrt {
        index: Option<Vec<Node>>,
        body: Vec<Node>,
    },
    Delimited {
        left: Delim,
        body: Vec<Node>,
        right: Delim,
    },
    /// A delimiter at a size (`\big(`, `\Bigg]`): ems tall.
    Sized {
        delim: Delim,
        ems: f32,
        class: Class,
    },
    /// A big operator (`\sum`).
    BigOp {
        text: &'static str,
        limits: Limits,
    },
    /// A function's name, upright (`\sin`, `\lim`, `\operatorname{rank}`).
    Function {
        name: String,
        limits: Limits,
    },
    Accent {
        accent: Accent,
        body: Vec<Node>,
    },
    /// A brace over or under a part (`\overbrace`), what it says set beyond it.
    Brace {
        over: bool,
        body: Vec<Node>,
        note: Option<Vec<Node>>,
    },
    /// A part with others set over and under it (`\overset`, `\stackrel`).
    Stack {
        over: Option<Vec<Node>>,
        base: Vec<Node>,
        under: Option<Vec<Node>>,
    },
    Table {
        rows: Vec<Vec<Vec<Node>>>,
        kind: TableKind,
    },
    /// A space, in ems (`\,`, `\quad`); negative for `\!`.
    Space(f32),
    /// The style of what follows changes (`\displaystyle`).
    Restyle(Style),
    /// A frame around a part (`\boxed`).
    Boxed(Vec<Node>),
}

#[cfg(test)]
mod tests;
