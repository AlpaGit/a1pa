//! Mermaid diagrams (a ```` ```mermaid ```` block), drawn natively: a flowchart is read
//! (`parse`), laid out in layers (`layout`) and drawn in the theme's colors (`element`). Any
//! other diagram, or a flowchart with what is not drawn here, shows as its source, as code.

mod element;
pub mod layout;
mod parse;

pub use element::{Colors, DiagramView};
pub use parse::parse;

/// Which way a flowchart flows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Down,
    Up,
    Right,
    Left,
}

/// The outline of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeShape {
    Rect,
    Round,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    Diamond,
    Hexagon,
    Parallelogram,
    Trapezoid,
    Asymmetric,
}

/// How an edge's line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Solid,
    Dotted,
    Thick,
    /// Laid out, not drawn (`~~~`).
    Unseen,
}

/// What an edge's end shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    None,
    Arrow,
    Circle,
    Cross,
}

#[derive(Debug, PartialEq)]
pub struct Node {
    pub id: String,
    /// Its label's lines.
    pub label: Vec<String>,
    pub shape: NodeShape,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
    pub line: Line,
    pub head: Head,
    /// An arrow at its start too (`<-->`).
    pub both: bool,
}

#[derive(Debug, PartialEq)]
pub struct Flowchart {
    pub dir: Dir,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[cfg(test)]
mod tests;
