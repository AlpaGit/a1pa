//! A flowchart laid out in layers, the way most drawn flowcharts are: each edge points one way
//! (a cycle is turned back on itself), each node takes the layer after the longest path to it,
//! an edge crossing layers passes through points of its own, the layers are ordered to cross
//! less, and each node moves towards its neighbours. Every edge spans two layers at least, its
//! label (if any) on the layer between. Pure: the text's widths come from a `Measure`.

use super::{Dir, Flowchart, Head, Line, NodeShape};

/// The width of some text in the diagram's font, in pixels.
pub trait Measure {
    fn width(&mut self, text: &str) -> f32;
}

/// A node placed: its box (centre and size) and its lines, each centred.
#[derive(Debug, PartialEq)]
pub struct Placed {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub shape: NodeShape,
    pub lines: Vec<String>,
}

/// An edge placed: the points it passes, from its start to its end, and its label's box.
#[derive(Debug, PartialEq)]
pub struct Path {
    pub points: Vec<(f32, f32)>,
    pub line: Line,
    pub head: Head,
    pub both: bool,
    pub label: Option<(String, f32, f32, f32, f32)>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Drawn {
    pub width: f32,
    pub height: f32,
    pub nodes: Vec<Placed>,
    pub edges: Vec<Path>,
    /// How tall a line of text is.
    pub line_height: f32,
}

/// Spaces between things, in pixels at a 14-pixel font, scaled with it.
const PAD_X: f32 = 14.0;
const PAD_Y: f32 = 9.0;
const NODE_GAP: f32 = 28.0;
const RANK_GAP: f32 = 18.0;
const MARGIN: f32 = 4.0;

/// One element of a layer: a node, or a point an edge passes through.
#[derive(Clone, Copy)]
struct Item {
    /// Its size along the layer, and across it.
    along: f32,
    across: f32,
}

pub fn lay(chart: &Flowchart, font: f32, measure: &mut dyn Measure) -> Drawn {
    let k = font / 14.0;
    let line_height = (font * 1.4).round();
    let flows_down = matches!(chart.dir, Dir::Down | Dir::Up);
    let n = chart.nodes.len();
    // Each node's size, and its lines.
    // Built once per layout, one entry per node (a few hundred at most), like the tables below.
    let sizes: Vec<(f32, f32)> = chart
        .nodes
        .iter()
        .map(|node| {
            let text_w = node
                .label
                .iter()
                .map(|l| measure.width(l))
                .fold(0.0, f32::max);
            let text_h = line_height * node.label.len().max(1) as f32;
            let (w, h) = (text_w + 2.0 * PAD_X * k, text_h + 2.0 * PAD_Y * k);
            match node.shape {
                NodeShape::Diamond => (
                    text_w * 1.3 + text_h * 1.2 + PAD_X * k,
                    text_h * 1.6 + w * 0.25,
                ),
                NodeShape::Circle => (w.max(h), w.max(h)),
                NodeShape::Hexagon => (w + h * 0.5, h),
                NodeShape::Stadium | NodeShape::Asymmetric => (w + h * 0.4, h),
                NodeShape::Parallelogram | NodeShape::Trapezoid => (w + h * 0.6, h),
                NodeShape::Cylinder => (w, h + 10.0 * k),
                _ => (w, h),
            }
        })
        .collect();
    let item_of = |(w, h): (f32, f32)| {
        if flows_down {
            Item {
                along: w,
                across: h,
            }
        } else {
            Item {
                along: h,
                across: w,
            }
        }
    };

    // Edges pointed one way: a depth-first walk turns back the edges that close a cycle.
    let mut reversed = vec![false; chart.edges.len()];
    let mut state = vec![0u8; n];
    for start in 0..n {
        walk(chart, start, &mut state, &mut reversed);
    }
    let ends = |e: usize| {
        let edge = &chart.edges[e];
        if reversed[e] {
            (edge.to, edge.from)
        } else {
            (edge.from, edge.to)
        }
    };

    // Layers: the longest path to each node, every edge two layers long at least.
    let mut rank = vec![0usize; n];
    for _ in 0..n {
        let mut moved = false;
        for e in 0..chart.edges.len() {
            let (a, b) = ends(e);
            if a != b && rank[b] < rank[a] + 2 {
                rank[b] = rank[a] + 2;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let ranks = rank.iter().max().map_or(1, |r| r + 1);

    // The items of the layers: the nodes, then each edge's points between its ends. These
    // tables (and those below) are the diagram's own, a few dozen entries each, built once per
    // layout; indexes link them, nothing is shared.
    let mut items: Vec<Item> = sizes.iter().map(|s| item_of(*s)).collect();
    // The nodes' layers, to which the edges' points are added.
    let mut layer_of: Vec<usize> = rank.clone();
    let mut chains: Vec<Vec<usize>> = Vec::with_capacity(chart.edges.len());
    let mut labels: Vec<Option<(usize, f32, f32)>> = vec![None; chart.edges.len()];
    for (e, label) in labels.iter_mut().enumerate() {
        let (a, b) = ends(e);
        // The items an edge passes, kept for its points: a few per edge.
        let mut chain = vec![a];
        if a != b {
            let middle = (rank[a] + rank[b]) / 2;
            for r in rank[a] + 1..rank[b] {
                let mut item = Item {
                    along: 0.0,
                    across: 0.0,
                };
                if r == middle
                    && let Some(text) = &chart.edges[e].label
                {
                    let size = (measure.width(text) + 8.0 * k, line_height + 2.0 * k);
                    item = item_of(size);
                    *label = Some((items.len(), size.0, size.1));
                }
                items.push(item);
                layer_of.push(r);
                chain.push(items.len() - 1);
            }
        }
        chain.push(b);
        chains.push(chain);
    }
    let count = items.len();
    // Each item's neighbours above and below, read by every sweep.
    let mut up: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut down: Vec<Vec<usize>> = vec![Vec::new(); count];
    for chain in &chains {
        for pair in chain.windows(2) {
            if pair[0] != pair[1] {
                down[pair[0]].push(pair[1]);
                up[pair[1]].push(pair[0]);
            }
        }
    }

    // Order within the layers: first as met, then by the mean place of the neighbours.
    // The items of each layer, in their order, which the sweeps change.
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); ranks];
    for (item, r) in layer_of.iter().enumerate() {
        layers[*r].push(item);
    }
    // Each item's place in its layer, read by its neighbours' keys.
    let mut place = vec![0.0f32; count];
    let index = |layers: &[Vec<usize>], place: &mut [f32]| {
        for layer in layers {
            for (i, item) in layer.iter().enumerate() {
                place[*item] = i as f32;
            }
        }
    };
    index(&layers, &mut place);
    for sweep in 0..8 {
        let downward = sweep % 2 == 0;
        for i in 0..ranks.saturating_sub(1) {
            // Down from the second layer, or up from the one before the last.
            let r = if downward { i + 1 } else { ranks - 2 - i };
            let near = if downward { &up } else { &down };
            // A layer's items by their key, sorted: one layer at a time.
            let mut keyed: Vec<(f32, usize)> = layers[r]
                .iter()
                .map(|&item| {
                    let ns = &near[item];
                    let key = if ns.is_empty() {
                        place[item]
                    } else {
                        ns.iter().map(|m| place[*m]).sum::<f32>() / ns.len() as f32
                    };
                    (key, item)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
            // The layer in its new order, in place of the old one.
            layers[r] = keyed.into_iter().map(|(_, item)| item).collect();
            index(&layers, &mut place);
        }
    }

    // Along the layers: packed, then each item drawn towards its neighbours, never closer to
    // the next than the gap.
    let gap = NODE_GAP * k;
    let gap_of = |a: usize, b: usize| {
        if a < n && b < n { gap } else { gap / 2.0 }
    };
    // Each item's centre along its layer, moved by the passes below.
    let mut centre = vec![0.0f32; count];
    for layer in &layers {
        let mut x = 0.0;
        for (i, &item) in layer.iter().enumerate() {
            if i > 0 {
                x += gap_of(layer[i - 1], item);
            }
            centre[item] = x + items[item].along / 2.0;
            x += items[item].along;
        }
    }
    for _ in 0..12 {
        for layer in &layers {
            // Where each item would be, amid its neighbours: a layer's few places.
            let want: Vec<f32> = layer
                .iter()
                .map(|&item| {
                    let (sum, count) = up[item]
                        .iter()
                        .chain(&down[item])
                        .fold((0.0, 0usize), |(s, c), m| (s + centre[*m], c + 1));
                    if count == 0 {
                        centre[item]
                    } else {
                        sum / count as f32
                    }
                })
                .collect();
            // Left to right at the wanted places, pushed right where they would overlap; then
            // the same right to left, and each item takes the middle of both.
            // Two passes over the same wishes: one copy for the first.
            let mut from_left = want.clone();
            for i in 1..layer.len() {
                let (a, b) = (layer[i - 1], layer[i]);
                let least =
                    from_left[i - 1] + (items[a].along + items[b].along) / 2.0 + gap_of(a, b);
                from_left[i] = from_left[i].max(least);
            }
            let mut from_right = want;
            for i in (0..layer.len().saturating_sub(1)).rev() {
                let (a, b) = (layer[i], layer[i + 1]);
                let most =
                    from_right[i + 1] - (items[a].along + items[b].along) / 2.0 - gap_of(a, b);
                from_right[i] = from_right[i].min(most);
            }
            let mut last: Option<(usize, f32)> = None;
            for (i, &item) in layer.iter().enumerate() {
                let mut c = (from_left[i] + from_right[i]) / 2.0;
                if let Some((before, at)) = last {
                    c = c.max(
                        at + (items[before].along + items[item].along) / 2.0 + gap_of(before, item),
                    );
                }
                centre[item] = c;
                last = Some((item, c));
            }
        }
    }
    let lowest = (0..count)
        .map(|i| centre[i] - items[i].along / 2.0)
        .fold(f32::INFINITY, f32::min);
    let highest = (0..count)
        .map(|i| centre[i] + items[i].along / 2.0)
        .fold(f32::NEG_INFINITY, f32::max);
    for c in &mut centre {
        *c -= lowest;
    }
    let along_total = (highest - lowest).max(0.0);

    // Across the layers: each layer as deep as its deepest item.
    // Two numbers per layer.
    let mut depth = vec![0.0f32; ranks];
    for (item, r) in layer_of.iter().enumerate() {
        depth[*r] = depth[*r].max(items[item].across);
    }
    let mut middle = vec![0.0f32; ranks];
    let mut y = 0.0;
    for r in 0..ranks {
        middle[r] = y + depth[r] / 2.0;
        y += depth[r] + RANK_GAP * k;
    }
    let across_total = (y - RANK_GAP * k).max(0.0);

    // Into the page: down, up, right or left.
    let m = MARGIN * k;
    let point = |along: f32, across: f32| -> (f32, f32) {
        match chart.dir {
            Dir::Down => (m + along, m + across),
            Dir::Up => (m + along, m + across_total - across),
            Dir::Right => (m + across, m + along),
            Dir::Left => (m + across_total - across, m + along),
        }
    };
    let at = |item: usize| point(centre[item], middle[layer_of[item]]);
    let nodes: Vec<Placed> = chart
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let (x, y) = at(i);
            Placed {
                x,
                y,
                w: sizes[i].0,
                h: sizes[i].1,
                shape: node.shape,
                // Owned: the drawing outlives the chart it was laid out from.
                lines: node.label.clone(),
            }
        })
        .collect();
    // The drawing's edges, owned by it.
    let edges: Vec<Path> = chart
        .edges
        .iter()
        .enumerate()
        .map(|(e, edge)| {
            // The edge's points, owned by the drawing.
            let mut points: Vec<(f32, f32)> = chains[e].iter().map(|i| at(*i)).collect();
            if reversed[e] {
                points.reverse();
            }
            let label = labels[e]
                .zip(edge.label.as_ref())
                .map(|((item, w, h), text)| {
                    let (x, y) = at(item);
                    // Owned: the drawing outlives the chart.
                    (text.clone(), x, y, w, h)
                });
            if let [first, .., last] = points.as_slice() {
                let (first, last) = (*first, *last);
                let (a, b) = (edge.from, edge.to);
                let second = points[1];
                let before_last = points[points.len() - 2];
                let start = clip(&nodes[a], first, second);
                let end = clip(&nodes[b], last, before_last);
                let len = points.len();
                points[0] = start;
                points[len - 1] = end;
            }
            let mut label = label;
            if edge.from == edge.to {
                points = self_loop(&nodes[edge.from], flows_down, k);
                // Its label beside the loop, past its far side.
                if let Some(text) = &edge.label {
                    let (w, h) = (measure.width(text) + 8.0 * k, line_height + 2.0 * k);
                    let far = points[1];
                    let (x, y) = if flows_down {
                        (far.0 + 4.0 * k + w / 2.0, (points[1].1 + points[2].1) / 2.0)
                    } else {
                        ((points[1].0 + points[2].0) / 2.0, far.1 + 4.0 * k + h / 2.0)
                    };
                    // Owned: the drawing outlives the chart.
                    label = Some((text.clone(), x, y, w, h));
                }
            }
            Path {
                points,
                line: edge.line,
                head: edge.head,
                both: edge.both,
                label,
            }
        })
        .collect();
    let (mut width, mut height) = if flows_down {
        (along_total + 2.0 * m, across_total + 2.0 * m)
    } else {
        (across_total + 2.0 * m, along_total + 2.0 * m)
    };
    // What reaches past the layers (a loop, its label) widens the drawing to hold it.
    for edge in &edges {
        for (x, y) in &edge.points {
            width = width.max(x + m);
            height = height.max(y + m);
        }
        if let Some((_, x, y, w, h)) = &edge.label {
            width = width.max(x + w / 2.0 + m);
            height = height.max(y + h / 2.0 + m);
        }
    }
    Drawn {
        width,
        height,
        nodes,
        edges,
        line_height,
    }
}

/// The depth-first walk that turns back the edges closing a cycle (0: not seen, 1: on the way,
/// 2: done).
fn walk(chart: &Flowchart, node: usize, state: &mut [u8], reversed: &mut [bool]) {
    if state[node] != 0 {
        return;
    }
    state[node] = 1;
    for (e, edge) in chart.edges.iter().enumerate() {
        if edge.from != node || edge.to == node {
            continue;
        }
        match state[edge.to] {
            1 => reversed[e] = true,
            0 => walk(chart, edge.to, state, reversed),
            _ => {}
        }
    }
    state[node] = 2;
}

/// Where the line from a node's centre towards `toward` leaves the node's outline.
fn clip(node: &Placed, centre: (f32, f32), toward: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (toward.0 - centre.0, toward.1 - centre.1);
    if dx == 0.0 && dy == 0.0 {
        return centre;
    }
    let (hw, hh) = (node.w / 2.0, node.h / 2.0);
    let t = match node.shape {
        NodeShape::Diamond => 1.0 / (dx.abs() / hw + dy.abs() / hh),
        NodeShape::Circle => hw / (dx * dx + dy * dy).sqrt(),
        _ => {
            let tx = if dx == 0.0 {
                f32::INFINITY
            } else {
                hw / dx.abs()
            };
            let ty = if dy == 0.0 {
                f32::INFINITY
            } else {
                hh / dy.abs()
            };
            tx.min(ty)
        }
    };
    (centre.0 + t * dx, centre.1 + t * dy)
}

/// An edge from a node to itself: a loop on its side, as wide as the text is large (`k`).
fn self_loop(node: &Placed, flows_down: bool, k: f32) -> Vec<(f32, f32)> {
    let (x, y, hw, hh) = (node.x, node.y, node.w / 2.0, node.h / 2.0);
    let out = 18.0 * k;
    // Four corners of a loop, owned by the drawing like any edge's points.
    if flows_down {
        vec![
            (x + hw, y - hh / 2.0),
            (x + hw + out, y - hh / 2.0),
            (x + hw + out, y + hh / 2.0),
            (x + hw, y + hh / 2.0),
        ]
    } else {
        vec![
            (x - hw / 2.0, y + hh),
            (x - hw / 2.0, y + hh + out),
            (x + hw / 2.0, y + hh + out),
            (x + hw / 2.0, y + hh),
        ]
    }
}
