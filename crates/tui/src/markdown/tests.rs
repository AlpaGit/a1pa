use super::*;

fn text(lines: &[Line<'_>]) -> Vec<String> {
    lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .map(|s| s.trim_end().to_string())
        .collect()
}

#[test]
fn titles_lists_and_paragraphs() {
    let md = "Intro.\n\n## Plan\n\n- one\n- two\n  - nested\n\n1. first\n2. second\n\nEnd.";
    assert_eq!(
        text(&render(md, 40)),
        vec![
            "Intro.",
            "",
            "Plan",
            "",
            "- one",
            "- two",
            "  - nested",
            "",
            "1. first",
            "2. second",
            "",
            "End."
        ]
    );
}

#[test]
fn code_has_its_gutter_or_its_background_and_language() {
    let md = "Before\n\n```rust\nfn main() {}\n```\n\nAfter";
    // The terminal's named colors: no background, a quiet gutter; a word by its weight.
    theme::set(theme::Theme::ansi());
    let lines = render(md, 20);
    assert_eq!(
        text(&lines),
        vec!["Before", "", "  rust", "│ fn main() {}", "", "After"]
    );
    let inline = render("Use `x` here", 20);
    assert!(inline[0].spans.iter().any(|s| {
        s.content == "x"
            && s.style.bg.is_none()
            && s.style
                .add_modifier
                .contains(ratatui::style::Modifier::BOLD)
    }));
    // A theme whose code has a background: the block is as wide as the text, on it.
    theme::set(theme::Theme::own(true));
    let lines = render(md, 20);
    assert_eq!(
        text(&lines),
        vec!["Before", "", " rust", " fn main() {}", "", "After"]
    );
    assert_eq!(lines[3].width(), 20);
    assert_eq!(lines[3].spans[0].style, theme::code());
    let inline = render("Use `x` here", 20);
    assert!(
        inline[0]
            .spans
            .iter()
            .any(|s| s.content == "x" && s.style.bg.is_some())
    );
    theme::set(theme::Theme::ansi());
}

#[test]
fn quotes_rules_links_and_emphasis() {
    let lines = render(
        "> Said **once**.\n\n---\n\n[site](https://a.b) and *this*",
        30,
    );
    let t = text(&lines);
    assert_eq!(t[0], "│ Said once.");
    assert!(t[2].starts_with("────"));
    assert_eq!(t[4], "site (https://a.b) and this");
}

#[test]
fn tables_in_columns_or_rows() {
    let md = "| a | bb |\n|---|---|\n| 1 | 2 |";
    assert_eq!(text(&render(md, 30)), vec!["a │ bb", "──┼───", "1 │ 2"]);
    // Too wide: each row a record, its cells named by the header's.
    let wide = "| aaaaaaaaaa | bbbbbbbbbb |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |";
    assert_eq!(
        text(&render(wide, 14)),
        vec![
            "aaaaaaaaaa: 1",
            "bbbbbbbbbb: 2",
            "",
            "aaaaaaaaaa: 3",
            "bbbbbbbbbb: 4"
        ]
    );
}

/// A bare address is a link from its scheme to its end, without the punctuation of its sentence
/// nor a parenthesis it did not open; cut over lines, each piece is the same link; the window's
/// rule, so both interfaces link the same text.
#[test]
fn bare_addresses_are_links_to_their_end() {
    let urls = |t: &str| -> Vec<String> {
        render_linked(t, 80)
            .1
            .urls
            .iter()
            .map(|u| u.to_string())
            .collect()
    };
    assert_eq!(urls("(see https://a.b/c)."), vec!["https://a.b/c"]);
    assert_eq!(
        urls("https://w.org/Rust_(language), then"),
        vec!["https://w.org/Rust_(language)"]
    );
    assert!(urls("http:// alone, and `https://code.example` in code").is_empty());
    assert_eq!(
        urls("[here](https://fr.wikipedia.org/wiki/Événement) [there](notes.md) [t](C:/x/t.exe)"),
        vec!["https://fr.wikipedia.org/wiki/%C3%89v%C3%A9nement"],
        "escaped past ASCII; a path alone opens nothing, a drive's letter is no scheme"
    );
    let long = "https://example.com/a/very/long/path";
    let (_, links) = render_linked(&format!("See {long}."), 16);
    let cells: u16 = links.places.iter().map(|p| p.w).sum();
    assert_eq!(usize::from(cells), long.len());
    assert!(links.places.len() > 1);
}
