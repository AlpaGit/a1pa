use super::*;
use crate::markdown::model::*;

fn blocks(source: &str) -> Vec<Block> {
    Document::parse(source).blocks
}

fn paragraph_text(block: &Block) -> &str {
    match block {
        Block::Paragraph(inline) => &inline.text,
        other => panic!("not a paragraph: {other:?}"),
    }
}

#[test]
fn paragraphs_and_headings() {
    let doc = blocks("# Title\n\nSome *calm* text.\n\n### Small");
    assert_eq!(doc.len(), 3);
    match &doc[0] {
        Block::Heading { level, content } => {
            assert_eq!(*level, 1);
            assert_eq!(content.text, "Title");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(paragraph_text(&doc[1]), "Some calm text.");
    assert!(matches!(doc[2], Block::Heading { level: 3, .. }));
}

#[test]
fn inline_styles_become_contiguous_spans() {
    let doc = blocks("a **b *c*** ~~d~~ `e`");
    let Block::Paragraph(inline) = &doc[0] else {
        panic!()
    };
    let pad = CODE_PAD;
    assert_eq!(inline.text, format!("a b c d {pad}e{pad}"));
    let mut covered = 0;
    for span in &inline.spans {
        assert_eq!(span.range.start, covered, "spans are contiguous");
        covered = span.range.end;
    }
    assert_eq!(covered, inline.text.len());
    let style_of = |needle: &str| {
        let at = inline.text.find(needle).unwrap();
        inline
            .spans
            .iter()
            .find(|span| span.range.contains(&at))
            .unwrap()
            .style
    };
    assert!(style_of("b").strong && !style_of("b").emphasis);
    assert!(style_of("c").strong && style_of("c").emphasis);
    assert!(style_of("d").strike);
    assert!(style_of("e").code);
    assert_eq!(style_of("a"), SpanStyle::default());
}

#[test]
fn links_explicit_and_bare() {
    let doc = blocks("See [the **docs**](https://a.dev/x) or https://b.dev/y).");
    let Block::Paragraph(inline) = &doc[0] else {
        panic!()
    };
    assert_eq!(inline.links, vec!["https://a.dev/x", "https://b.dev/y"]);
    let ranges = inline.link_ranges();
    assert_eq!(ranges.len(), 2);
    assert_eq!(&inline.text[ranges[0].0.clone()], "the docs");
    assert_eq!(&inline.text[ranges[1].0.clone()], "https://b.dev/y");
    assert_eq!(ranges[1].1, 1);
}

#[test]
fn bare_urls_keep_balanced_parentheses_and_skip_empty_schemes() {
    assert_eq!(
        find_url("x https://w.org/A_(b) y"),
        Some(("x ", "https://w.org/A_(b)", " y"))
    );
    assert_eq!(
        find_url("http:// then http://ok.dev."),
        Some(("http:// then ", "http://ok.dev", "."))
    );
    assert_eq!(find_url("no links here"), None);
}

#[test]
fn fenced_code_keeps_text_and_language() {
    let doc = blocks("```rust title\nfn main() {\n    *x\n}\n```\n");
    assert_eq!(
        doc,
        vec![Block::Code {
            lang: Some("rust".into()),
            code: "fn main() {\n    *x\n}".into(),
            closed: true,
        }]
    );
}

#[test]
fn unclosed_fence_renders_as_code_while_streaming() {
    let doc = blocks("Intro\n\n```py\nprint(1)\n");
    assert_eq!(doc.len(), 2);
    assert_eq!(
        doc[1],
        Block::Code {
            lang: Some("py".into()),
            code: "print(1)".into(),
            closed: false,
        }
    );
}

#[test]
fn nested_lists_tight_and_loose() {
    let doc = blocks("- one\n- two\n  1. a\n  2. b\n- [x] done\n\n3. three\n4. four\n");
    assert_eq!(doc.len(), 2);
    let Block::List { start, items } = &doc[0] else {
        panic!()
    };
    assert_eq!(*start, None);
    assert_eq!(items.len(), 3);
    assert_eq!(paragraph_text(&items[0].blocks[0]), "one");
    let Block::List { start, items: sub } = &items[1].blocks[1] else {
        panic!("{:?}", items[1])
    };
    assert_eq!((*start, sub.len()), (Some(1), 2));
    assert_eq!(items[2].task, Some(true));
    assert_eq!(paragraph_text(&items[2].blocks[0]), "done");
    assert!(matches!(&doc[1], Block::List { start: Some(3), items } if items.len() == 2));
}

#[test]
fn quotes_rules_and_breaks() {
    let doc = blocks("> quoted\n> line\n\n---\n\nhard  \nbreak");
    let Block::Quote(inner) = &doc[0] else {
        panic!()
    };
    assert_eq!(paragraph_text(&inner[0]), "quoted line");
    assert_eq!(doc[1], Block::Rule);
    assert_eq!(paragraph_text(&doc[2]), "hard\nbreak");
}

#[test]
fn tables_with_alignment() {
    let doc = blocks("| A | B |\n|:--|--:|\n| 1 | **2** |\n| 3 | 4 |\n");
    let Block::Table(table) = &doc[0] else {
        panic!("{doc:?}")
    };
    assert_eq!(table.aligns, vec![Align::Left, Align::Right]);
    assert_eq!(table.head.len(), 2);
    assert_eq!(table.head[1].text, "B");
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0][1].text, "2");
    assert!(table.rows[0][1].spans[0].style.strong);
}

#[test]
fn html_and_images_degrade_to_text() {
    let doc =
        blocks("<div>raw</div>\n\n![alt text](https://img.dev/a.png) ![](https://img.dev/b.png)");
    assert_eq!(paragraph_text(&doc[0]), "<div>raw</div>");
    let Block::Paragraph(inline) = &doc[1] else {
        panic!()
    };
    assert_eq!(inline.text, "alt text https://img.dev/b.png");
    assert_eq!(inline.link_ranges().len(), 2);
}

#[test]
fn empty_source_has_no_blocks() {
    assert!(blocks("").is_empty());
    assert!(blocks("\n\n").is_empty());
}

const STREAMED: &str = "# Plan\n\nIntro paragraph with **bold** and a [link](https://x.dev).\n\
Setext title\n===\n\n- one\n- two\n\n  continued\n- three\n\n1. a\n2. b\n\n10. after a gap\n\n\
> quote\nlazy line\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n|\n\n\
    indented code\n\n---\n\nText\n- interrupting list\n\nFinal words https://y.dev/end.\n";

#[test]
fn streaming_char_by_char_matches_a_full_parse() {
    let mut doc = Document::parse("");
    let mut source = String::new();
    for ch in STREAMED.chars() {
        source.push(ch);
        doc.reparse_tail(&source);
        assert_eq!(
            doc.blocks,
            Document::parse(&source).blocks,
            "after {source:?}"
        );
    }
}

#[test]
fn streaming_in_chunks_matches_a_full_parse() {
    let mut doc = Document::parse("");
    let mut source = String::new();
    let chars: Vec<char> = STREAMED.chars().collect();
    for chunk in chars.chunks(7) {
        source.extend(chunk);
        doc.reparse_tail(&source);
    }
    assert_eq!(doc, Document::parse(&source));
}

/// A user's message reads its Markdown as a reply does, but a line break typed inside a
/// paragraph stays a line break (a reply reads it as a space), also once the text grows.
#[test]
fn a_message_keeps_its_line_breaks_and_reads_its_marks() {
    let written = "**gras** et `code`\nligne deux\n# titre\n- un\n  suite";
    let doc = Document::lines(written).blocks;
    assert_eq!(doc.len(), 3, "{doc:?}");
    assert_eq!(
        paragraph_text(&doc[0]),
        "gras et \u{202F}code\u{202F}\nligne deux"
    );
    let Block::Paragraph(inline) = &doc[0] else {
        unreachable!()
    };
    assert!(inline.spans[0].style.strong);
    assert!(matches!(doc[1], Block::Heading { level: 1, .. }));
    let Block::List { items, .. } = &doc[2] else {
        panic!("{doc:?}")
    };
    assert_eq!(paragraph_text(&items[0].blocks[0]), "un\nsuite");
    // A reply reads the same line break as a space.
    assert_eq!(paragraph_text(&blocks("a\nb")[0]), "a b");
    let mut grown = Document::lines("");
    let mut source = String::new();
    for c in written.chars() {
        source.push(c);
        grown.reparse_tail(&source);
    }
    assert_eq!(grown, Document::lines(written));
    // Read again in place (its words once its files are known), it stays a message.
    grown.reparse("a\nb");
    assert_eq!(paragraph_text(&grown.blocks[0]), "a\nb");
}

/// Where a reply's reading would show something else than what was typed, a message shows what
/// was typed: its backslashes, its dollars, the indent of a line it broke, and its text when it
/// would draw nothing.
#[test]
fn a_message_shows_what_was_typed() {
    let doc =
        Document::lines("D:\\w\\.git \\\\x \\*y*\necho $HOME/$USER\n    at merge (v.rs:1)").blocks;
    assert_eq!(
        paragraph_text(&doc[0]),
        "D:\\w\\.git \\\\x \\*y*\necho $HOME/$USER\n    at merge (v.rs:1)"
    );
    // A reply reads the same text as Markdown.
    assert_ne!(paragraph_text(&blocks("\\*y* $a$")[0]), "\\*y* $a$");
    for nothing in ["---", "#", "[1]: https://example.com", ">"] {
        let doc = Document::lines(nothing).blocks;
        assert_eq!(doc.len(), 1, "{nothing}");
        assert_eq!(paragraph_text(&doc[0]), nothing);
    }
    // In a list, the indent of a broken line is the list's own.
    let Block::List { items, .. } = &Document::lines("- a\n  b").blocks[0] else {
        panic!()
    };
    assert_eq!(paragraph_text(&items[0].blocks[0]), "a\nb");
}

/// A formula in a line is written in its line, in the formula's face; one on its own lines is a
/// block between the paragraphs around it; one that cannot be read is a code block of its TeX;
/// prices stay prices.
#[test]
fn formulas_in_a_line_and_on_their_own() {
    let doc = blocks("Area $x^2$ here.");
    let Block::Paragraph(inline) = &doc[0] else {
        panic!("{doc:?}")
    };
    assert_eq!(inline.text, "Area x\u{B2} here.");
    assert!(
        inline
            .spans
            .iter()
            .any(|s| s.style.math && s.style.emphasis)
    );
    let doc = blocks("Before\n$$\n\\frac{a}{b}\n$$\nafter.");
    assert_eq!(doc.len(), 3, "{doc:?}");
    assert_eq!(paragraph_text(&doc[0]), "Before");
    assert!(matches!(&doc[1], Block::Math { tex, .. } if tex == "\\frac{a}{b}"));
    assert_eq!(paragraph_text(&doc[2]), "after.");
    let doc = blocks(r"$$\unknown{x}$$");
    assert!(
        matches!(&doc[0], Block::Code { lang: Some(l), code, .. } if l == "latex" && code == r"\unknown{x}"),
        "{doc:?}"
    );
    assert_eq!(
        paragraph_text(&blocks("It costs $5 and $10.")[0]),
        "It costs $5 and $10."
    );
    let doc = blocks("Then\n\\[y = 1\\]\nand \\(z\\).");
    assert!(
        doc.iter().any(|b| matches!(b, Block::Math { .. })),
        "{doc:?}"
    );
}

/// A reply with formulas, streamed character by character, reads as the whole of it does.
#[test]
fn streaming_formulas_matches_a_full_parse() {
    let text =
        "Let $f(x) = x^2$.\n\n$$\n\\int_0^1 f(x)\\,dx = \\frac{1}{3}\n$$\n\nAnd \\(y\\) too.\n";
    let mut doc = Document::parse("");
    let mut source = String::new();
    for ch in text.chars() {
        source.push(ch);
        doc.reparse_tail(&source);
        assert_eq!(
            doc.blocks,
            Document::parse(&source).blocks,
            "after {source:?}"
        );
    }
}

/// Dollars around a price in brackets stay text; a formula in a script of a word is written
/// there; a formula in a list item stays in its item; a fence in a quote is closed by the
/// quoted fence.
#[test]
fn formulas_in_their_places() {
    let prices = "The Pro plan ($20) and the Team plan ($30) are fine.";
    assert_eq!(paragraph_text(&blocks(prices)[0]), prices);
    assert_eq!(
        paragraph_text(&blocks("CO$_2$ rises.")[0]),
        "CO\u{2082} rises."
    );
    let doc = blocks("- $$E = mc^2$$ (Einstein)\n- Newton\n");
    let Block::List { items, .. } = &doc[0] else {
        panic!("{doc:?}")
    };
    assert_eq!(items.len(), 2, "{doc:?}");
    assert!(
        items[0]
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Math { .. })),
        "{doc:?}"
    );
    let quoted = blocks("> ```rust\n> let a = 1;\n> ```\n");
    let Block::Quote(inner) = &quoted[0] else {
        panic!("{quoted:?}")
    };
    assert!(
        matches!(&inner[0], Block::Code { closed: true, .. }),
        "{quoted:?}"
    );
    // Outside a quote, a line that starts with a mark is code, not the fence.
    let unquoted = blocks("```rust\nlet a = 1;\n> ```\n");
    assert!(
        matches!(&unquoted[0], Block::Code { closed: false, .. }),
        "{unquoted:?}"
    );
    let open = blocks("> ```rust\n> let a = 1;\n");
    let Block::Quote(inner) = &open[0] else {
        panic!("{open:?}")
    };
    assert!(
        matches!(&inner[0], Block::Code { closed: false, .. }),
        "{open:?}"
    );
}

/// A command a reply writes in inline code is read as one (its view draws it as a link where it
/// knows it), in reading order; a path, words that are no command, code inside a link and a
/// user's message are not.
#[test]
fn a_replys_commands_in_inline_code_are_found() {
    let reply = Document::parse(
        "Run `/review 12`, not `/usr/bin` nor `cargo test`.\n\n- then `/model`\n\n[`/x`](https://a.b)",
    );
    assert_eq!(commands_in(&reply.blocks), ["/review 12", "/model"]);
    let message = Document::lines("Run `/review 12`.");
    assert!(commands_in(&message.blocks).is_empty());
}

/// A file's changed lines: the code as written, indents and blank lines kept, apart from the
/// signs drawn beside it; a line added or removed takes its color, a line kept none.
#[test]
fn changed_lines_keep_their_code_apart_from_their_signs() {
    use crate::markdown::tint::Tint;
    let doc = Document::changes("+    let a = 1;\n \n-b\n kept\n+\n");
    let [Block::Changes(changes)] = &doc.blocks[..] else {
        panic!("{:?}", doc.blocks)
    };
    assert_eq!(&*changes.code, "    let a = 1;\n\nb\nkept\n");
    assert_eq!(&*changes.signs, "+\n \n\u{2212}\n \n+");
    let tinted = |text: &'static str, tints: &[(std::ops::Range<usize>, Tint)]| {
        tints
            .iter()
            .map(|(range, tint)| (&text[range.clone()], *tint))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        tinted("    let a = 1;\n\nb\nkept\n", &changes.tints),
        [("    let a = 1;", Tint::Inserted), ("b", Tint::Deleted)]
    );
    assert_eq!(
        tinted("+\n \n\u{2212}\n \n+", &changes.sign_tints),
        [
            ("+", Tint::Inserted),
            ("\u{2212}", Tint::Deleted),
            ("+", Tint::Inserted)
        ]
    );
    assert!(Document::changes("").blocks.is_empty());
}
