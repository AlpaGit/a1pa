use super::{TITLE_LEN, ready_len};

/// A line of prose, long enough to show its words as they come (`TITLE_LEN`).
const PROSE: &str = "Pour migrer sans coupure, on copie les données en continu vers la base neuve";

fn ready(text: &str) -> &str {
    &text[..ready_len(text)]
}

/// The prose, then `rest`.
fn p(rest: &str) -> String {
    format!("{PROSE} {rest}")
}

#[test]
fn whole_words_of_the_line_being_written() {
    assert!(PROSE.len() > TITLE_LEN);
    assert_eq!(ready(&p("et voi")), p("et"));
    assert_eq!(
        ready(&format!("Bonjour.\n\n{PROSE} et la")),
        format!("Bonjour.\n\n{PROSE} et")
    );
    assert_eq!(ready("- un deux tr"), "- un deux");
    assert_eq!(ready("* un deux tr"), "* un deux");
    assert_eq!(ready("1. un deux tr"), "1. un deux");
    // A bullet alone would show an empty item.
    assert_eq!(ready("Intro.\n- un"), "Intro.\n");
    assert_eq!(ready("Intro.\n12. un"), "Intro.\n");
    assert_eq!(ready("Intro.\n> Une cit"), "Intro.\n> Une");
    // Short lines may be a title: they show whole, once a line says they are not.
    assert_eq!(ready("Bonjour, voi"), "");
    assert_eq!(ready("Bonjour.\n"), "");
    assert_eq!(ready("Bonjour.\nLa sui"), "");
    assert_eq!(ready("a\nb\n"), "");
    assert_eq!(ready("a\nb\n\n"), "a\nb\n\n");
    assert_eq!(ready(&format!("a\n{PROSE} et")), format!("a\n{PROSE}"));
}

#[test]
fn an_open_mark_holds_the_words_after_it() {
    assert_eq!(ready(&p("un **mot gras et")), p("un"));
    assert_eq!(ready(&p("un **mot gras** et la")), p("un **mot gras** et"));
    assert_eq!(ready(&p("lance `cargo test --wor")), p("lance"));
    assert_eq!(
        ready(&p("lance `cargo test` puis re")),
        p("lance `cargo test` puis")
    );
    assert_eq!(ready(&p("voir [la doc](https://exa")), p("voir"));
    assert_eq!(
        ready(&p("voir [la doc](https://x.y) et en")),
        p("voir [la doc](https://x.y) et")
    );
    assert_eq!(ready(&p("un *peu et")), p("un"));
    assert_eq!(ready(&p("un _peu et")), p("un"));
    // Words, not marks: an underscore inside a name (ASCII or accented), a comparison.
    assert_eq!(
        ready(&p("la variable snake_case est la")),
        p("la variable snake_case est")
    );
    assert_eq!(
        ready(&p("le champ créé_par est la")),
        p("le champ créé_par est")
    );
    assert_eq!(ready(&p("le mot कि_x est la")), p("le mot कि_x est"));
    assert_eq!(ready(&p("si a < b alors c")), p("si a < b alors"));
    assert_eq!(
        ready(&p("un \\*vrai astérisque et")),
        p("un \\*vrai astérisque")
    );
    // Prose starting with inline code, strikethrough or a bold label streams word by word once it
    // can no longer become a fence or a bold-only title.
    let code_lead = format!("`adapt.rs` {PROSE} et la");
    assert_eq!(ready(&code_lead), format!("`adapt.rs` {PROSE} et"));
    let strike_lead = format!("~~ancien~~ {PROSE} et la");
    assert_eq!(ready(&strike_lead), format!("~~ancien~~ {PROSE} et"));
    let bold_lead = format!("**Cause :** {PROSE} et la");
    assert_eq!(ready(&bold_lead), format!("**Cause :** {PROSE} et"));
    let colon_lead = format!("**Cause**: {PROSE} et la");
    assert_eq!(ready(&colon_lead), format!("**Cause**: {PROSE} et"));
}

#[test]
fn a_line_that_may_turn_into_something_else_waits() {
    assert_eq!(ready("Intro.\n## Plan de tra"), "Intro.\n");
    assert_eq!(ready("Intro.\n\n**Étapes à sui"), "Intro.\n\n");
    assert_eq!(ready(&format!("Intro.\n\n**{PROSE}**: ")), "Intro.\n\n");
    assert_eq!(ready(&format!("Intro.\n\n***{PROSE}*** ")), "Intro.\n\n");
    assert_eq!(ready("Intro.\n| a | b"), "Intro.\n");
    assert_eq!(ready("Intro.\n``` rust"), "Intro.\n");
    assert_eq!(ready("Intro.\n\n``"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n- - -"), "Intro.\n");
    assert_eq!(ready("Intro.\n\n<details open"), "Intro.\n\n");
}

#[test]
fn a_short_line_waits_for_the_next_one_not_to_underline_it() {
    // Maybe underlined: the line waits, and nothing of the underline shows.
    assert_eq!(ready("Intro.\n\nTitre\n"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nTitre\n-"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nTitre\n--- "), "Intro.\n\n");
    // Underlined: a title, waiting for its content like any title; never text first,
    // restyled into a title a moment later.
    assert_eq!(ready("Intro.\n\nTitre\n---\n"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nTitre\n---\n\n"), "Intro.\n\n");
    assert_eq!(
        ready("Intro.\n\nTitre\n---\n\nContenu.\n\n"),
        "Intro.\n\nTitre\n---\n\nContenu.\n\n"
    );
    assert_eq!(
        ready("Titre\n===\n\nContenu.\n\n"),
        "Titre\n===\n\nContenu.\n\n"
    );
    // Not underlined: it shows as soon as a line says so, one that cannot go on with it.
    assert_eq!(ready("Intro.\n\nTitre\n- un"), "Intro.\n\nTitre\n");
    assert_eq!(ready("Intro.\n\nTitre\n## Plan"), "Intro.\n\nTitre\n");
    assert_eq!(ready("Intro.\n\nTitre\n\n"), "Intro.\n\nTitre\n\n");
    // A short line going on with it may still be underlined, all of the paragraph with it.
    assert_eq!(ready("Intro.\n\nTitre\nSuite"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nTitre\n-x"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nAb\nCd\n"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nAb\nCd\n---\n"), "Intro.\n\n");
    assert_eq!(ready("Intro.\n\nAb\nCd\n\n"), "Intro.\n\nAb\nCd\n\n");
    // A single mark is no rule: text, which a line of `=` underlines.
    assert_eq!(ready("_\n"), "");
    assert_eq!(ready("_\n==\n"), "");
    // Lines ending with a carriage return wait the same.
    assert_eq!(ready("<\n--\r"), "");
    assert_eq!(ready("<\n--\r\n"), "");
    // A rule after a blank line underlines nothing; a list item or a quote goes on over
    // the lines after it, and none of them is a title.
    assert_eq!(ready("Intro.\n\n---\n"), "Intro.\n\n---\n");
    assert_eq!(ready("- un\ndeux\n---\n"), "- un\ndeux\n---\n");
    assert_eq!(ready("> un\ndeux\n---\n"), "> un\ndeux\n---\n");
    // Prose is no title: its words came as they came.
    assert_eq!(ready(&format!("{PROSE}\n")), format!("{PROSE}\n"));
}

#[test]
fn a_title_waits_for_its_content() {
    assert_eq!(ready("Intro.\n## Plan\n"), "Intro.\n");
    assert_eq!(ready("Intro.\n## Plan\n\n"), "Intro.\n");
    assert_eq!(ready("Intro.\n## Plan\n\nD'abord"), "Intro.\n");
    assert_eq!(
        ready(&format!("Intro.\n## Plan\n\n{PROSE} et")),
        format!("Intro.\n## Plan\n\n{PROSE}")
    );
    assert_eq!(ready("Intro.\n## Plan\n\nD'abord.\n"), "Intro.\n");
    assert_eq!(
        ready("Intro.\n## Plan\n\nD'abord.\n\n"),
        "Intro.\n## Plan\n\nD'abord.\n\n"
    );
    assert_eq!(ready("**Étapes :**\n"), "");
    assert_eq!(ready("**Étapes**:\n- un\n"), "**Étapes**:\n- un\n");
    // Bold inside a sentence is no title.
    assert_eq!(ready("**Un** et **deux**\n\n"), "**Un** et **deux**\n\n");
    assert_eq!(ready("#hashtag\n\n"), "#hashtag\n\n");
}

#[test]
fn a_table_waits_for_its_separator() {
    assert_eq!(ready("| a | b |\n"), "");
    assert_eq!(ready("| a | b |\n|---|---|\n"), "| a | b |\n|---|---|\n");
    assert_eq!(
        ready("| a | b |\n|---|---|\n| 1 | 2 |\n"),
        "| a | b |\n|---|---|\n| 1 | 2 |\n"
    );
}

#[test]
fn code_shows_as_written() {
    assert_eq!(ready("```rust\nfn main() {\n"), "```rust\nfn main() {\n");
    assert_eq!(ready("```rust\nlet x = **y"), "```rust\nlet x =");
    // A title-looking line inside code is code.
    assert_eq!(ready("```\n# not a title\n"), "```\n# not a title\n");
    assert_eq!(ready("```\nx\n```\n## Next\n"), "```\nx\n```\n");
    // A longer fence is not closed by a shorter one.
    assert_eq!(ready("````\n```\n# x\n"), "````\n```\n# x\n");
    // What may close the block waits.
    assert_eq!(ready("```\nx\n`` "), "```\nx\n");
    // An underline-looking line inside code is code.
    assert_eq!(ready("```\nx\n---\n"), "```\nx\n---\n");
}

/// A formula shows once it is closed: in a line, the words after its opening wait, and its
/// signs are not Markdown's marks; on its own lines, nothing from its opening on.
#[test]
fn a_formula_shows_once_closed() {
    assert_eq!(ready(&p("vaut $x^2 + y")), p("vaut"));
    assert_eq!(ready(&p("vaut $x^2$ et la")), p("vaut $x^2$ et"));
    assert_eq!(
        ready(&p(r"soit \(a_i * b_j\) et la")),
        p(r"soit \(a_i * b_j\) et")
    );
    let open = format!("{PROSE}.\n\n$$\nx = \\frac{{1}}{{2}}\n");
    assert_eq!(ready(&open), format!("{PROSE}.\n\n"));
    let closed = format!("{open}$$\n\n{PROSE} et la");
    assert_eq!(ready(&closed), format!("{open}$$\n\n{PROSE} et"));
    let bracket = format!("{PROSE}.\n\n\\[\nx\n");
    assert_eq!(ready(&bracket), format!("{PROSE}.\n\n"));
    // Code is code: dollars in it open nothing.
    let code = format!("{PROSE} `$$` et la");
    assert_eq!(ready(&code), format!("{PROSE} `$$` et"));
    // A price opens nothing; an escaped bracket in a sentence holds nothing past its line.
    assert_eq!(
        ready(&p("pour $20 par mois et la")),
        p("pour $20 par mois et")
    );
    let escaped = format!("{PROSE} voir t\\[0\\] ici.\n\n{PROSE} et la");
    assert_eq!(
        ready(&escaped),
        format!("{PROSE} voir t\\[0\\] ici.\n\n{PROSE} et")
    );
    // A formula opened in a line waits for its closing.
    assert_eq!(ready(&p("soit \\[ E = mc^2 et la")), p("soit"));
}

#[test]
fn it_only_grows() {
    let text = format!(
        "Intro **gras** et `code` puis [lien](https://x.y) fin.\n## Plan\n\n\
         | a | b |\n|---|---|\n| 1 | 2 |\n```\nlet a = b * c;\n```\n\
         - un _deux_ trois\nFin snake_case < 3.\n\nTitre\n---\n\n{PROSE} et la suite.\n\
         Sous-titre\n===\nTexte.\n\nAb\nCd\n---\n\n_\n==\n\n<\r\n--\r\nfin\r\n\n\
         Soit $x_i * y$ et \\(a\\).\n\n$$\n\\frac{{1}}{{2}}\n$$\n\n{PROSE}.\n\
         {PROSE} puis \\[ E = mc^2 et la suite sans fin\n\n\
         **Cause :** {PROSE} créé_par moi.\n\n***{PROSE}*** \nContenu.\n\n\
         `adapt.rs` {PROSE} et ~~ancien~~ {PROSE}.\n\nFin, $20 le mois.\n\n"
    );
    let mut last = 0;
    for end in 0..=text.len() {
        if text.is_char_boundary(end) {
            let n = ready_len(&text[..end]);
            assert!(n >= last, "shrank at {end}: {:?}", &text[..end]);
            last = n;
        }
    }
    assert_eq!(last, text.len());
}
