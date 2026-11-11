use super::layout::{Item, Laid, Measure, Shape, lay};
use super::plain::plain;
use super::source::dollars;
use super::*;

/// Every character half its size wide.
struct Half;

impl Measure for Half {
    fn width(&mut self, text: &str, _: Face, size: f32) -> f32 {
        text.chars().count() as f32 * size / 2.0
    }
}

fn written(tex: &str) -> String {
    let nodes = parse(tex).unwrap_or_else(|| panic!("{tex} reads"));
    plain(&nodes).into_iter().map(|(t, _)| t).collect()
}

fn texts(laid: &Laid) -> Vec<(&str, f32, f32, f32)> {
    laid.items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                x, y, text, size, ..
            } => Some((text.as_str(), *x, *y, *size)),
            _ => None,
        })
        .collect()
}

fn set(tex: &str, display: bool) -> Laid {
    let nodes = parse(tex).unwrap_or_else(|| panic!("{tex} reads"));
    lay(&nodes, 16.0, display, &mut Half)
}

/// The commands models write read into their parts; letters are italic, the rest upright.
#[test]
fn a_formula_reads_into_its_parts() {
    let nodes = parse(r"\frac{a}{b} + x_i^2 - \sqrt[3]{y}").unwrap();
    assert!(matches!(nodes[0], Node::Frac { rule: true, .. }));
    assert!(matches!(
        &nodes[2],
        Node::Scripts {
            sub: Some(_),
            sup: Some(_),
            ..
        }
    ));
    assert!(matches!(&nodes[4], Node::Sqrt { index: Some(_), .. }));
    let Node::Atom { face, .. } = &parse("x").unwrap()[0] else {
        panic!()
    };
    assert!(face.italic);
    let table = parse(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}").unwrap();
    let Node::Table { rows, kind } = &table[0] else {
        panic!("{table:?}")
    };
    assert_eq!((rows.len(), rows[0].len()), (2, 2));
    assert_eq!(
        *kind,
        TableKind::Matrix(Delim::Paren(true), Delim::Paren(false))
    );
    assert!(matches!(
        parse(r"\left( x \right]").unwrap()[0],
        Node::Delimited {
            left: Delim::Paren(true),
            right: Delim::Bracket(false),
            ..
        }
    ));
    assert_eq!(
        written(r"\mathbb{R}^n \in \mathcal{L}"),
        "\u{211D}\u{207F} \u{2208} \u{2112}"
    );
    assert_eq!(written(r"x = 1 \text{ if } y"), "x = 1 if y");
}

/// A formula with anything unknown here is not read: it shows as written.
#[test]
fn what_is_not_known_leaves_the_formula_as_written() {
    for tex in [
        r"\foo",
        "{x",
        r"\frac{a}",
        "x^",
        "x}",
        r"\begin{tikzpicture}\end{tikzpicture}",
        r"\left( x",
    ] {
        assert_eq!(parse(tex), None, "{tex}");
    }
}

/// In a line, a formula is written in plain characters: scripts in Unicode's small ones where
/// each has its own, else marked; a fraction with a slash; a leading minus close to its term.
#[test]
fn a_formula_in_a_line_is_written_in_plain_characters() {
    assert_eq!(written("x^2 + y^2 = z^2"), "x\u{B2} + y\u{B2} = z\u{B2}");
    assert_eq!(written(r"\alpha_i"), "\u{3B1}\u{1D62}");
    assert_eq!(written(r"\frac{a+b}{c}"), "(a + b)/c");
    assert_eq!(written(r"e^{\pi}"), "e^\u{3C0}");
    assert_eq!(written(r"e^{i \pi t}"), "e^(i\u{3C0}t)");
    assert_eq!(written("-x"), "\u{2212}x");
    assert_eq!(written(r"\sqrt{2}"), "\u{221A}2");
    assert_eq!(written(r"O(n \log n)"), "O(n log n)");
    assert_eq!(written(r"\frac{n(n+1)}{2}"), "n(n + 1)/2");
    assert_eq!(written(r"a\hat{x}"), "ax\u{302}");
    let faces: Vec<bool> = plain(&parse("2x").unwrap())
        .iter()
        .map(|(_, f)| f.italic)
        .collect();
    assert_eq!(
        faces,
        [false, true],
        "the number upright, the letter italic"
    );
}

/// A fraction stacks its parts around its rule, the numerator above; scripts are smaller, the
/// superscript raised; a sum in a display carries its limits above and below it, centred.
#[test]
fn a_display_stacks_fractions_scripts_and_limits() {
    let frac = set(r"\frac{abc}{d}", true);
    let parts = texts(&frac);
    // Each letter is a piece: "a", "b" and "c" over "d".
    let (num, den) = (parts[0], parts[3]);
    assert!(num.2 < 0.0 && den.2 > 0.0, "{parts:?}");
    assert!(
        frac.items.iter().any(|i| matches!(i, Item::Rule { .. })),
        "the rule"
    );
    assert!(frac.width >= 3.0 * 8.0, "as wide as its widest part");
    let scripts = set("x^2", false);
    let parts = texts(&scripts);
    assert!(parts[1].2 < 0.0 && parts[1].3 < 16.0, "{parts:?}");
    let sum = set(r"\sum_{i=1}^{n} i", true);
    let parts = texts(&sum);
    let op = parts.iter().find(|p| p.0 == "\u{2211}").unwrap();
    // A variable is drawn in its letter of mathematics: n as U+1D45B.
    let n = parts.iter().find(|p| p.0 == "\u{1D45B}").unwrap();
    assert!(
        n.2 < op.2 - 10.0,
        "the upper limit above the sign: {parts:?}"
    );
    // Inline, the limits go to the side.
    let inline = set(r"\sum_{i=1}^{n}", false);
    let side = texts(&inline);
    let op = side.iter().find(|p| p.0 == "\u{2211}").unwrap();
    let n = side.iter().find(|p| p.0 == "\u{1D45B}").unwrap();
    assert!(n.1 > op.1, "{side:?}");
}

/// A matrix draws its rows one under the other between two drawn delimiters that span them;
/// a root draws its sign and its bar over what it holds.
#[test]
fn matrices_and_roots_draw_what_grows() {
    let m = set(r"\begin{bmatrix} 1 & 2 \\ 3 & 4 \end{bmatrix}", true);
    let delims: Vec<f32> = m
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Shape {
                shape: Shape::Delim(_),
                h,
                ..
            } => Some(*h),
            _ => None,
        })
        .collect();
    assert_eq!(delims.len(), 2);
    let parts = texts(&m);
    let one = parts.iter().find(|p| p.0 == "1").unwrap();
    let three = parts.iter().find(|p| p.0 == "3").unwrap();
    assert!(three.2 > one.2, "rows stack");
    assert!(delims[0] > three.2 - one.2, "the delimiters span the rows");
    let root = set(r"\sqrt{x+1}", true);
    assert!(root.items.iter().any(|i| matches!(
        i,
        Item::Shape {
            shape: Shape::Radical,
            ..
        }
    )));
}

/// `\(...\)` and `\[...\]` read as dollars, the text the same length; code, escaped marks and a
/// mark without its pair are left as written.
#[test]
fn bracketed_formulas_read_as_dollars() {
    let cases = [
        (r"a \(x^2\) b \[y\]", r"a ${x^2}$ b \[y\]"),
        ("a\n\\[y\\]", "a\n$$y$$"),
        ("> \\[\n> y\n> \\]", "> $$\n> y\n> $$"),
        (r"`\(x\)` \(y\)", r"`\(x\)` ${y}$"),
        ("```\n\\(x\\)\n```\n", "```\n\\(x\\)\n```\n"),
        (r"\\(x\\)", r"\\(x\\)"),
        (r"only \( open", r"only \( open"),
        ("\\(a\n\nb\\)", "\\(a\n\nb\\)"),
    ];
    for (from, to) in cases {
        let out = dollars(from);
        assert_eq!(out, to, "{from}");
        assert_eq!(out.len(), from.len());
    }
}

/// What models write often reads as written: upright letters by their command, a delimited
/// group with an arrow in it, a fraction of two digits without braces, a logarithm with its
/// base, a function before its parenthesis; too deep a formula is not read.
#[test]
fn common_writings_read_as_meant() {
    let faces: Vec<bool> = plain(&parse(r"\mathrm{d}x").unwrap())
        .iter()
        .map(|(_, f)| f.italic)
        .collect();
    assert_eq!(faces, [false, true], "d upright, x italic");
    assert!(matches!(
        parse(r"\left( x \rightarrow y \right)").unwrap()[0],
        Node::Delimited { .. }
    ));
    assert!(matches!(
        parse(r"\frac12").unwrap()[0],
        Node::Frac { rule: true, .. }
    ));
    assert_eq!(written(r"n \log_2 n"), "n log\u{2082} n");
    assert_eq!(written(r"\sin(x)"), "sin(x)");
    let deep = format!("{}x{}", "{".repeat(100), "}".repeat(100));
    assert_eq!(parse(&deep), None);
}

/// A formula's marks are not read inside a link or an indented block of code, and `\[` opens a
/// formula only at the start of a line.
#[test]
fn marks_in_links_and_code_stay() {
    for text in [
        r"see [\(x\)](https://a.b) here",
        "    \\(x\\)\n",
        r"an array t\[0\] here",
    ] {
        assert_eq!(dollars(text), text);
    }
}
