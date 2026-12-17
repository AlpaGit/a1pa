use super::layout::{Measure, lay};
use super::*;

/// Every character 7 pixels wide.
struct Seven;

impl Measure for Seven {
    fn width(&mut self, text: &str) -> f32 {
        text.chars().count() as f32 * 7.0
    }
}

const FLOW: &str = "flowchart TD
    A[Message envoyé] --> B{Fichiers prêts ?}
    B -->|oui| C[Appel du modèle]
    B -->|non| D[Lecture des fichiers]
    D --> C
    C --> E([Réponse affichée])
    classDef hot fill:#f00
";

/// A flowchart reads into its nodes (shapes, labels) and edges (labels, lines, heads); a fan
/// (`A & B --> C`) is one edge each; the classes and colours are left to the theme.
#[test]
fn a_flowchart_reads_into_nodes_and_edges() {
    let chart = parse(FLOW).unwrap();
    assert_eq!(chart.dir, Dir::Down);
    let shapes: Vec<(&str, NodeShape)> = chart
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.shape))
        .collect();
    assert_eq!(
        shapes,
        [
            ("A", NodeShape::Rect),
            ("B", NodeShape::Diamond),
            ("C", NodeShape::Rect),
            ("D", NodeShape::Rect),
            ("E", NodeShape::Stadium)
        ]
    );
    assert_eq!(chart.nodes[1].label, ["Fichiers prêts ?"]);
    assert_eq!(chart.edges.len(), 5);
    assert_eq!(chart.edges[1].label.as_deref(), Some("oui"));
    let chart = parse("graph LR; a & b -.-> c; c == fin ==> d; d -- non --- e; e <--> f").unwrap();
    assert_eq!(chart.dir, Dir::Right);
    let edges: Vec<(usize, usize, Line, Head, bool)> = chart
        .edges
        .iter()
        .map(|e| (e.from, e.to, e.line, e.head, e.both))
        .collect();
    assert_eq!(
        edges,
        [
            (0, 2, Line::Dotted, Head::Arrow, false),
            (1, 2, Line::Dotted, Head::Arrow, false),
            (2, 3, Line::Thick, Head::Arrow, false),
            (3, 4, Line::Solid, Head::None, false),
            (4, 5, Line::Solid, Head::Arrow, true),
        ]
    );
    assert_eq!(chart.edges[2].label.as_deref(), Some("fin"));
    assert_eq!(chart.edges[3].label.as_deref(), Some("non"));
    assert_eq!(
        parse("graph TD\n  x[\"un<br>deux\"]").unwrap().nodes[0].label,
        ["un", "deux"]
    );
}

/// What is not drawn here shows as written: another kind of diagram, a group, a broken line.
#[test]
fn what_is_not_drawn_here_shows_as_written() {
    for source in [
        "sequenceDiagram\n  A->>B: hi",
        "pie\n  \"a\": 1",
        "flowchart TD\n  subgraph one\n  a --> b\n  end",
        "flowchart TD\n  a -> b",
        "flowchart XY\n  a --> b",
        "",
    ] {
        assert_eq!(parse(source), None, "{source}");
    }
}

/// Laid out, each edge goes down the page (right in a flowchart that flows right), a label sits
/// between its two nodes, nodes of a layer never overlap, and a cycle is drawn too.
#[test]
fn a_flowchart_lays_out_in_layers() {
    let chart = parse(FLOW).unwrap();
    let drawn = lay(&chart, 14.0, &mut Seven);
    let y = |id: &str| {
        let k = chart.nodes.iter().position(|n| n.id == id).unwrap();
        drawn.nodes[k].y
    };
    assert!(y("A") < y("B") && y("B") < y("D") && y("D") < y("C") && y("C") < y("E"));
    let label = drawn.edges[1].label.as_ref().unwrap();
    assert!(label.2 > y("B") && label.2 < y("C"), "{label:?}");
    for (i, a) in drawn.nodes.iter().enumerate() {
        for b in &drawn.nodes[i + 1..] {
            let apart =
                (a.x - b.x).abs() >= (a.w + b.w) / 2.0 || (a.y - b.y).abs() >= (a.h + b.h) / 2.0;
            assert!(apart, "{a:?} and {b:?} overlap");
        }
    }
    assert!(
        drawn
            .nodes
            .iter()
            .all(|n| n.x - n.w / 2.0 >= 0.0 && n.x + n.w / 2.0 <= drawn.width)
    );
    let right = parse("graph LR\n a --> b --> c --> a").unwrap();
    let drawn = lay(&right, 14.0, &mut Seven);
    assert!(drawn.nodes[0].x < drawn.nodes[1].x && drawn.nodes[1].x < drawn.nodes[2].x);
    assert_eq!(drawn.edges.len(), 3);
    assert!(drawn.edges.iter().all(|e| e.points.len() >= 2));
}

/// A node's loop to itself keeps its label, beside the loop, and the drawing holds both; a chart
/// too large to read is shown as written.
#[test]
fn loops_keep_their_labels_and_huge_charts_stay_written() {
    let chart = parse("graph TD\n  a -->|again| a\n  a --> b").unwrap();
    let drawn = lay(&chart, 14.0, &mut Seven);
    let (_, x, _, w, _) = drawn.edges[0].label.clone().expect("the loop's label");
    let a = &drawn.nodes[0];
    assert!(x - w / 2.0 > a.x + a.w / 2.0, "beside the node");
    assert!(x + w / 2.0 <= drawn.width, "inside the drawing");
    let huge: String = (0..300)
        .map(|i| format!("  n{i} --> n{}\n", i + 1))
        .collect();
    assert_eq!(parse(&format!("graph TD\n{huge}")), None);
}
