use gpui::{Bounds, point, px, size};

use super::*;

fn piece(text: &str, joint: Joint) -> PieceText {
    PieceText {
        text: SharedString::from(text.to_owned()),
        joint,
        lead: None,
        code: Vec::new(),
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// A selection across pieces copies each one's words set apart as they were drawn: blocks by a
/// blank line, list items and rows by a line break, cells by a tab, a list item's marker first
/// when it is copied from its start; the pads drawn around inline code are left out, a narrow
/// space typed in the text is kept.
#[test]
fn a_selection_copies_as_the_text_was_drawn() {
    let pad = CODE_PAD;
    let code = format!("Run {pad}cargo{pad} now\u{202F}!");
    let mut run = piece(&code, Joint::Block);
    run.code.push(4..4 + 3 + 5 + 3);
    let mut item = piece("first", Joint::Block);
    item.lead = Some("- ".into());
    let mut second = piece("second", Joint::Line);
    second.lead = Some("- ".into());
    let pieces = [
        piece("Title", Joint::Block),
        run,
        item,
        second,
        piece("a", Joint::Block),
        piece("b", Joint::Cell),
        piece("c", Joint::Line),
    ];
    let all = (Spot::new(0, 0), Spot::new(6, 1));
    assert_eq!(
        copied(&pieces, all),
        "Title\n\nRun cargo now\u{202F}!\n\n- first\n- second\n\na\tb\nc"
    );
    // From the middle of a word to the middle of another: no marker where an item is cut.
    assert_eq!(
        copied(&pieces, (Spot::new(0, 2), Spot::new(2, 3))),
        "tle\n\nRun cargo now\u{202F}!\n\n- fir"
    );
    assert_eq!(
        copied(&pieces, (Spot::new(2, 1), Spot::new(3, 6))),
        "irst\n- second"
    );
    // An end past a piece's length is read as its end; an empty range copies nothing.
    assert_eq!(copied(&pieces, (Spot::new(4, 0), Spot::new(4, 99))), "a");
    assert_eq!(copied(&pieces, (Spot::new(4, 1), Spot::new(5, 0))), "");
    // A spot inside a character (a piece parsed again under it) is read at its start.
    let accents = [piece("été", Joint::Block)];
    assert_eq!(copied(&accents, (Spot::new(0, 1), Spot::new(0, 4))), "ét");
}

/// A double click takes the word under it, a run of spaces, or a punctuation mark.
#[test]
fn a_double_click_takes_a_word() {
    let text = "Bonjour, l'été arrive";
    assert_eq!(&text[word_at(text, 2)], "Bonjour");
    assert_eq!(&text[word_at(text, 7)], ",");
    assert_eq!(&text[word_at(text, 8)], " ");
    // Inside a character of several bytes: its word.
    assert_eq!(&text[word_at(text, 12)], "l'été");
    assert_eq!(&text[word_at(text, text.len())], "arrive");
    assert_eq!(word_at("", 0), 0..0);
}

/// A point on a piece is on it; level with pieces (a table's row), on the nearest across;
/// between two pieces, at the end of the one above; above them all, at the first one's start;
/// below them all, at the last one's end.
#[test]
fn a_point_finds_the_nearest_piece() {
    // A paragraph, then a row of two cells.
    let pieces = [
        rect(0., 0., 300., 40.),
        rect(0., 60., 100., 20.),
        rect(150., 60., 100., 20.),
    ];
    let at = |x: f32, y: f32| nearest(pieces.iter().copied(), point(px(x), px(y)));
    assert_eq!(at(10., 10.), Some((0, Side::On)));
    assert_eq!(at(120., 70.), Some((1, Side::On)), "nearer the first cell");
    assert_eq!(at(140., 70.), Some((2, Side::On)), "nearer the second");
    assert_eq!(at(400., 70.), Some((2, Side::On)));
    assert_eq!(at(10., 50.), Some((0, Side::End)), "in the gap");
    assert_eq!(at(10., -5.), Some((0, Side::Start)));
    assert_eq!(at(10., 500.), Some((2, Side::End)));
    assert_eq!(nearest(std::iter::empty(), point(px(0.), px(0.))), None);
}

/// A drag by words keeps the word first pressed and grows a word at a time on either side; by
/// pieces, whole pieces; by characters, the press stays and the pointer leads.
#[test]
fn a_drag_extends_by_its_unit() {
    let len = |piece: usize| [10, 20, 30][piece];
    // Words are 5 bytes long, at 0, 5, 10...
    let word = |s: Spot| {
        let start = s.at / 5 * 5;
        (Spot::new(s.piece, start), Spot::new(s.piece, start + 5))
    };
    let pressed = Selection {
        anchor: Spot::new(1, 5),
        head: Spot::new(1, 10),
        dragging: Some(Unit::Words(Spot::new(1, 5), Spot::new(1, 10))),
    };
    let on = dragged(pressed, Spot::new(1, 17), len, word);
    assert_eq!((on.anchor, on.head), (Spot::new(1, 5), Spot::new(1, 20)));
    let back = dragged(pressed, Spot::new(0, 3), len, word);
    assert_eq!(
        (back.anchor, back.head),
        (Spot::new(1, 10), Spot::new(0, 0))
    );
    let inside = dragged(pressed, Spot::new(1, 6), len, word);
    assert_eq!(
        (inside.anchor, inside.head),
        (Spot::new(1, 5), Spot::new(1, 10)),
        "the word pressed stays whole"
    );

    let lines = Selection {
        anchor: Spot::new(1, 0),
        head: Spot::new(1, 20),
        dragging: Some(Unit::Pieces(1)),
    };
    let down = dragged(lines, Spot::new(2, 4), len, word);
    assert_eq!(
        (down.anchor, down.head),
        (Spot::new(1, 0), Spot::new(2, 30))
    );
    let up = dragged(lines, Spot::new(0, 4), len, word);
    assert_eq!((up.anchor, up.head), (Spot::new(1, 20), Spot::new(0, 0)));

    let chars = Selection {
        anchor: Spot::new(0, 4),
        head: Spot::new(0, 4),
        dragging: Some(Unit::Chars),
    };
    let moved = dragged(chars, Spot::new(2, 1), len, word);
    assert_eq!(
        (moved.anchor, moved.head),
        (Spot::new(0, 4), Spot::new(2, 1))
    );
    assert!(moved.holds(Spot::new(1, 0)) && !moved.holds(Spot::new(2, 2)));
    assert_eq!(moved.ordered(), (Spot::new(0, 4), Spot::new(2, 1)));
    assert!(
        !chars.holds(Spot::new(0, 4)),
        "an empty selection holds nothing"
    );
}
