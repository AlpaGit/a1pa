use super::*;

fn shown(text: &str, caret: Option<usize>) -> Vec<(&str, Paint)> {
    read(text)
        .paint(caret)
        .into_iter()
        .map(|(r, p)| (&text[r], p))
        .collect()
}

fn with(f: fn(&mut Paint)) -> Paint {
    let mut p = Paint::default();
    f(&mut p);
    p
}

#[test]
fn words_read_as_a_reply_reads_them_their_marks_faint_but_where_the_caret_is() {
    let faint = with(|p| p.faint = true);
    let bold = with(|p| p.bold = true);
    let code = with(|p| {
        p.code = true;
        p.chip = true;
    });
    let text = "Un **mot** et `code` puis *ceci* et snake_case_name.";
    assert_eq!(
        shown(text, Some(0)),
        [
            ("**", faint),
            ("mot", bold),
            ("**", faint),
            ("`", faint),
            ("code", code),
            ("`", faint),
            ("*", faint),
            ("ceci", with(|p| p.italic = true)),
            ("*", faint),
        ]
    );
    // The caret in the bold words: their marks read as text, the others stay faint; with no
    // focus, every mark is faint.
    let in_bold = text.find("mot").unwrap() + 1;
    assert_eq!(shown(text, Some(in_bold))[0], ("mot", bold));
    assert_eq!(shown(text, None)[0], ("**", faint));
    // Nested and mixed as CommonMark reads them: emphasis inside strong, an escaped star, a
    // longer run of backticks holding a shorter one, a star alone, nothing closed.
    let nested = shown("**Note: *this* matters**", None);
    assert!(nested.contains(&(
        "this",
        with(|p| {
            p.bold = true;
            p.italic = true;
        })
    )));
    assert!(
        shown(r"\*not italic\*", None)
            .iter()
            .all(|(_, p)| !p.italic)
    );
    assert!(shown("``a ` b``", None).contains(&("a ` b", code)));
    assert!(shown("2 * 3 = 6 et deux **sans fin", None).is_empty());
    assert!(shown("`a **b** c`", None).iter().all(|(_, p)| !p.bold));
}

#[test]
fn lines_read_as_headings_quotes_lists_and_code_blocks() {
    let faint = with(|p| p.faint = true);
    let muted = with(|p| p.muted = true);
    let text = "# Titre\n> cité\n> encore\n\n- un\n\n12. deux\n\n```rs\nlet a = 1;\n```\nfin";
    let got = shown(text, Some(text.len()));
    assert!(got.contains(&("# ", faint)), "{got:?}");
    assert!(got.contains(&("Titre", with(|p| p.bold = true))));
    // Each line's `>` is the quote's mark.
    assert_eq!(
        got.iter()
            .filter(|(t, p)| *t == "> " && *p == faint)
            .count(),
        2
    );
    assert!(got.contains(&("cité", muted)));
    assert!(got.contains(&("- ", muted)));
    assert!(got.contains(&("12. ", muted)));
    assert!(got.contains(&("let a = 1;", with(|p| p.code = true))));
    assert!(got.contains(&("```rs", faint)));
    // Not a heading, not a fence: `#hashtag`, a command indented in a pasted snippet, a fence
    // that holds a backtick in its words (inline code).
    assert!(shown("#hashtag", None).is_empty());
    assert!(shown("    # comment", None).iter().all(|(_, p)| !p.bold));
    let chip = with(|p| {
        p.code = true;
        p.chip = true;
    });
    assert!(shown("```code``` more", None).contains(&("code", chip)));
    let fence = shown("```code``` more\nnext", None);
    assert!(fence.iter().all(|(t, _)| !t.contains("next")));
}
