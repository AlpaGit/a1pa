//! A Mermaid flowchart (`flowchart TD`, `graph LR`) read into its nodes and its edges. Only
//! what can be drawn faithfully is read: another kind of diagram, or a flowchart with groups
//! (`subgraph`), is not, and shows as written.

use super::{Dir, Edge, Flowchart, Head, Line, Node, NodeShape};

/// How many nodes and edges a chart drawn here holds at most.
const NODES: usize = 200;
const EDGES: usize = 600;

/// The flowchart `source` describes; `None` for anything else.
pub fn parse(source: &str) -> Option<Flowchart> {
    let mut lines = statements(source);
    let head = lines.next()?;
    let mut words = head.split_whitespace();
    let kind = words.next()?;
    if kind != "flowchart" && kind != "graph" {
        return None;
    }
    let dir = match words.next() {
        None | Some("TD" | "TB") => Dir::Down,
        Some("BT") => Dir::Up,
        Some("LR") => Dir::Right,
        Some("RL") => Dir::Left,
        Some(_) => return None,
    };
    let mut chart = Flowchart {
        dir,
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    for line in lines {
        let first = line.split_whitespace().next().unwrap_or("");
        match first {
            // Colours, classes, links and comments: the theme draws every diagram alike.
            "classDef" | "class" | "style" | "linkStyle" | "click" | "direction" => continue,
            "subgraph" | "end" => return None,
            _ => {}
        }
        Chain::new(line, &mut chart).read()?;
    }
    // A chart past these is not one a reply draws to be read: shown as written.
    let drawable = chart.nodes.len() <= NODES && chart.edges.len() <= EDGES;
    (!chart.nodes.is_empty() && drawable).then_some(chart)
}

/// The statements of a source: its lines, split at `;`, without comments and blank ones.
fn statements(source: &str) -> impl Iterator<Item = &str> {
    source
        .lines()
        .flat_map(|line| line.split(';'))
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("%%"))
}

/// A statement being read: nodes joined by edges (`A --> B & C -->|yes| D`).
struct Chain<'a, 'c> {
    s: &'a str,
    at: usize,
    chart: &'c mut Flowchart,
}

impl<'a, 'c> Chain<'a, 'c> {
    fn new(s: &'a str, chart: &'c mut Flowchart) -> Self {
        Chain { s, at: 0, chart }
    }

    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    fn read(&mut self) -> Option<()> {
        let mut before = self.group()?;
        loop {
            self.skip_space();
            if self.rest().is_empty() {
                return Some(());
            }
            let edge = self.edge()?;
            let after = self.group()?;
            for &from in &before {
                for &to in &after {
                    self.chart.edges.push(Edge {
                        from,
                        to,
                        // Copied: each edge of a fan keeps its own label.
                        ..edge.clone()
                    });
                }
            }
            before = after;
        }
    }

    /// Nodes joined by `&`, as indexes into the chart.
    fn group(&mut self) -> Option<Vec<usize>> {
        let mut out = vec![self.node()?];
        loop {
            self.skip_space();
            if !self.rest().starts_with('&') {
                return Some(out);
            }
            self.at += 1;
            out.push(self.node()?);
        }
    }

    /// A node, with its shape and label if given here: its index (added the first time).
    fn node(&mut self) -> Option<usize> {
        self.skip_space();
        let rest = self.rest();
        let id_len = rest
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
            .map_or(rest.len(), |(i, _)| i);
        if id_len == 0 {
            return None;
        }
        let id = &rest[..id_len];
        self.at += id_len;
        let shaped = self.shape()?;
        // A class given in place (`A:::hot`): drawn alike.
        if self.rest().starts_with(":::") {
            let rest = &self.rest()[3..];
            let len = rest
                .find(|c: char| c.is_whitespace() || c == '&' || c == '-' || c == '=')
                .unwrap_or(rest.len());
            self.at += 3 + len;
        }
        let found = self.chart.nodes.iter().position(|n| n.id == id);
        match (found, shaped) {
            (Some(k), Some((shape, label))) => {
                self.chart.nodes[k].shape = shape;
                self.chart.nodes[k].label = label;
                Some(k)
            }
            (Some(k), None) => Some(k),
            (None, shaped) => {
                let (shape, label) = shaped.unwrap_or_else(|| (NodeShape::Rect, lines_of(id)));
                self.chart.nodes.push(Node {
                    // Owned: the chart outlives its source.
                    id: id.to_string(),
                    label,
                    shape,
                });
                Some(self.chart.nodes.len() - 1)
            }
        }
    }

    /// The shape and label right after a node's id, if any (`[text]`, `{text}`...).
    fn shape(&mut self) -> Option<Option<(NodeShape, Vec<String>)>> {
        const SHAPES: [(&str, &str, NodeShape); 14] = [
            ("(((", ")))", NodeShape::Circle),
            ("((", "))", NodeShape::Circle),
            ("([", "])", NodeShape::Stadium),
            ("[[", "]]", NodeShape::Subroutine),
            ("[(", ")]", NodeShape::Cylinder),
            ("[/", "/]", NodeShape::Parallelogram),
            ("[\\", "\\]", NodeShape::Parallelogram),
            ("[/", "\\]", NodeShape::Trapezoid),
            ("{{", "}}", NodeShape::Hexagon),
            ("[", "]", NodeShape::Rect),
            ("(", ")", NodeShape::Round),
            ("{", "}", NodeShape::Diamond),
            (">", "]", NodeShape::Asymmetric),
            ("[\\", "/]", NodeShape::Trapezoid),
        ];
        let rest = self.rest();
        for (open, close, shape) in SHAPES {
            let Some(inner) = rest.strip_prefix(open) else {
                continue;
            };
            let (label, len) = if let Some(quoted) = inner.strip_prefix('"') {
                let end = quoted.find('"')?;
                if !quoted[end + 1..].starts_with(close) {
                    continue;
                }
                (&quoted[..end], 1 + end + 1)
            } else {
                match inner.find(close) {
                    Some(end) => (&inner[..end], end),
                    None => continue,
                }
            };
            self.at += open.len() + len + close.len();
            return Some(Some((shape, lines_of(label))));
        }
        Some(None)
    }

    /// An edge: its line, its heads and its label (`-->`, `-.->`, `==>|yes|`, `-- yes -->`).
    fn edge(&mut self) -> Option<Edge> {
        self.skip_space();
        let rest = self.rest();
        let both = rest.starts_with('<');
        let body = &rest[usize::from(both)..];
        let run = body.len() - body.trim_start_matches(['-', '=', '.', '~']).len();
        if run < 2 {
            return None;
        }
        let marks = &body[..run];
        let after = &body[run..];
        let (head, head_len) = match after.chars().next() {
            Some('>') => (Head::Arrow, 1),
            Some('o') if after[1..].starts_with(char::is_whitespace) => (Head::Circle, 1),
            Some('x') if after[1..].starts_with(char::is_whitespace) => (Head::Cross, 1),
            _ => (Head::None, 0),
        };
        let mut line = line_of(marks)?;
        let mut used = usize::from(both) + run + head_len;
        let mut label = None;
        let mut head = head;
        // `-- text -->`: an open run, its text, then the run that ends the edge.
        if head == Head::None && run <= 2 && after.starts_with(' ') {
            let text_start = used;
            let tail = &rest[text_start..];
            let end = ["-->", "---", "==>", "===", ".->", ".-", "--o", "--x"]
                .iter()
                .filter_map(|m| tail.find(m).map(|at| (at, *m)))
                .min_by_key(|(at, _)| *at);
            if let Some((at, mark)) = end {
                // Owned: the chart outlives its source.
                label = Some(tail[..at].trim().to_string());
                let close = &tail[at..];
                let close_run = close.len() - close.trim_start_matches(['-', '=', '.']).len();
                let close_after = &close[close_run..];
                head = match close_after.chars().next() {
                    Some('>') => Head::Arrow,
                    Some('o') if mark == "--o" => Head::Circle,
                    Some('x') if mark == "--x" => Head::Cross,
                    _ => Head::None,
                };
                line = line_of(&close[..close_run]).unwrap_or(line);
                used = text_start + at + close_run + usize::from(head != Head::None);
            }
        }
        self.at += used;
        // `-->|text|`.
        if label.is_none() && self.rest().starts_with('|') {
            let inner = &self.rest()[1..];
            let end = inner.find('|')?;
            // Owned: the chart outlives its source.
            label = Some(inner[..end].trim().trim_matches('"').to_string());
            self.at += end + 2;
        }
        Some(Edge {
            from: 0,
            to: 0,
            label: label.filter(|l| !l.is_empty()),
            line,
            head,
            both: both && head == Head::Arrow,
        })
    }
}

/// An edge's line by its marks: dotted (`.`), thick (`=`), unseen (`~`), plain.
fn line_of(marks: &str) -> Option<Line> {
    Some(if marks.contains('~') {
        Line::Unseen
    } else if marks.contains('.') {
        Line::Dotted
    } else if marks.contains('=') {
        Line::Thick
    } else if marks.chars().all(|c| c == '-') {
        Line::Solid
    } else {
        return None;
    })
}

/// A label's lines: `<br>` breaks one, quotes and spaces around it are not drawn.
fn lines_of(label: &str) -> Vec<String> {
    let label = label.trim().trim_matches('"');
    // Owned: a node's lines, a few words.
    let mut out: Vec<String> = Vec::new();
    let mut rest = label;
    loop {
        let lower = rest.to_ascii_lowercase();
        match lower.find("<br") {
            Some(at) => {
                // Owned, as each line of the label.
                out.push(rest[..at].trim().to_string());
                let close = lower[at..].find('>').map_or(rest.len(), |c| at + c + 1);
                rest = &rest[close..];
            }
            None => {
                // Owned, as each line of the label.
                out.push(rest.trim().to_string());
                return out;
            }
        }
    }
}
