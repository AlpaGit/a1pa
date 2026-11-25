use super::*;

fn buffer(text: &str, caret: usize) -> EditBuffer {
    let mut buffer = EditBuffer::new(text);
    buffer.move_to(caret);
    buffer
}

#[test]
fn typing_replaces_the_selection() {
    let mut b = EditBuffer::new("hello world");
    b.set_selection(6, 11);
    b.insert("there", EditKind::Typing);
    assert_eq!(b.text(), "hello there");
    assert_eq!(b.selection(), 11..11);
}

#[test]
fn backspace_and_delete_respect_graphemes() {
    let mut b = EditBuffer::new("e\u{301}\u{1F44D}\u{1F3FD}x");
    b.move_to(b.len() - 1);
    b.backspace();
    assert_eq!(b.text(), "e\u{301}x");
    b.move_to(0);
    b.delete();
    assert_eq!(b.text(), "x");
}

#[test]
fn clamp_lands_on_char_boundaries() {
    let b = EditBuffer::new("é");
    assert_eq!(b.clamp(1), 0);
    assert_eq!(b.clamp(99), 2);
}

#[test]
fn word_motion_skips_spaces_and_punctuation() {
    let b = EditBuffer::new("foo, bar  baz");
    assert_eq!(b.prev_word(13), 10);
    assert_eq!(b.prev_word(10), 5);
    assert_eq!(b.prev_word(5), 0);
    assert_eq!(b.prev_word(2), 0);
    assert_eq!(b.next_word(0), 3);
    assert_eq!(b.next_word(3), 8);
    assert_eq!(b.next_word(8), 13);
    assert_eq!(b.next_word(13), 13);
}

#[test]
fn double_and_triple_click_ranges() {
    let b = EditBuffer::new("one two\nthree");
    assert_eq!(b.word_range_at(5), 4..7);
    assert_eq!(b.word_range_at(3), 3..4);
    assert_eq!(b.word_range_at(13), 8..13);
    assert_eq!(b.line_range_at(2), 0..7);
    assert_eq!(b.line_range_at(9), 8..13);
    assert_eq!(b.line_range_at(7), 0..7);
}

#[test]
fn reversed_selection_keeps_its_anchor() {
    let mut b = buffer("abcdef", 4);
    b.select_to(1);
    assert_eq!(b.selection(), 1..4);
    assert!(b.is_reversed());
    assert_eq!((b.anchor(), b.head()), (4, 1));
    b.select_to(6);
    assert_eq!(b.selection(), 4..6);
    assert!(!b.is_reversed());
}

#[test]
fn typing_undoes_word_by_word() {
    let mut b = EditBuffer::new("");
    for ch in "hello world".chars() {
        b.insert(&ch.to_string(), EditKind::Typing);
    }
    assert!(b.undo());
    assert_eq!(b.text(), "hello ");
    assert!(b.undo());
    assert_eq!(b.text(), "");
    assert!(!b.undo());
    assert!(b.redo());
    assert_eq!(b.text(), "hello ");
    assert!(b.redo());
    assert_eq!(b.text(), "hello world");
    assert_eq!(b.selection(), 11..11);
}

#[test]
fn caret_moves_split_undo_steps_and_edits_clear_redo() {
    let mut b = EditBuffer::new("");
    b.insert("a", EditKind::Typing);
    b.move_to(0);
    b.insert("b", EditKind::Typing);
    assert_eq!(b.text(), "ba");
    b.undo();
    assert_eq!(b.text(), "a");
    b.insert("c", EditKind::Other);
    assert!(!b.can_redo());
}

#[test]
fn consecutive_backspaces_are_one_step() {
    let mut b = EditBuffer::new("abc");
    b.backspace();
    b.backspace();
    assert_eq!(b.text(), "a");
    b.undo();
    assert_eq!(b.text(), "abc");
}

/// What an edit that emptied the field took away is the text before its step: all of it, for a
/// run of Backspace as for a selection deleted, a piece unfolded.
#[test]
fn a_run_of_deletions_that_empties_the_field_gives_the_text_it_began_on() {
    let mut b = EditBuffer::new("abc def ghi");
    assert_eq!(b.take_emptied(), None, "nothing deleted yet");
    // Words deleted one by one, each its own undo step: the run is one.
    for _ in 0..3 {
        b.delete_word_left();
    }
    assert_eq!(b.text(), "");
    assert_eq!(b.take_emptied().as_deref(), Some("abc def ghi"));
    assert_eq!(b.take_emptied(), None, "taken once");
    // Something written ends the run: the next one begins on what the field holds then.
    b.insert("xy", EditKind::Typing);
    b.backspace();
    b.backspace();
    assert_eq!(b.take_emptied().as_deref(), Some("xy"));
    // An undo that empties the field is no deletion.
    b.insert("z", EditKind::Other);
    b.undo();
    assert_eq!(b.text(), "");
    assert_eq!(b.take_emptied(), None);
    let mut b = with_piece();
    b.select_all();
    b.backspace();
    assert_eq!(
        b.take_emptied().as_deref(),
        Some("Look: one\ntwo\nthree thanks")
    );
}

#[test]
fn paste_is_its_own_step() {
    let mut b = EditBuffer::new("");
    b.insert("a", EditKind::Typing);
    b.insert("PASTE", EditKind::Other);
    b.undo();
    assert_eq!(b.text(), "a");
}

#[test]
fn delete_words() {
    let mut b = buffer("foo bar baz", 11);
    b.delete_word_left();
    assert_eq!(b.text(), "foo bar ");
    b.move_to(0);
    b.delete_word_right();
    assert_eq!(b.text(), " bar ");
}

#[test]
fn ime_composition_marks_then_commits() {
    let mut b = EditBuffer::new("x");
    b.replace_and_mark(None, "ni", None);
    assert_eq!(b.marked(), Some(1..3));
    b.replace_and_mark(None, "你", Some(0..0));
    assert_eq!(b.text(), "x你");
    assert_eq!(b.selection(), 1..1);
    b.replace(None, "你好", EditKind::Typing);
    assert_eq!(b.text(), "x你好");
    assert_eq!(b.marked(), None);
    b.undo();
    assert_eq!(b.text(), "x");
}

#[test]
fn set_text_resets_history() {
    let mut b = EditBuffer::new("");
    b.insert("draft", EditKind::Other);
    b.set_text("restored");
    assert!(!b.can_undo());
    assert_eq!(b.selection(), 8..8);
}

/// "Look: " then a piece standing for a three-line paste, then " thanks"; the caret at the end.
fn with_piece() -> EditBuffer {
    let mut b = EditBuffer::new("Look: ");
    b.insert_piece("[3 lines]", "one\ntwo\nthree".into());
    b.insert(" thanks", EditKind::Other);
    b
}

/// A piece acts as one character: one Backspace or Delete takes it whole, in an undo step of its
/// own; the arrows and the words step over it; the caret never lands inside it, nor a selection
/// across half of it.
#[test]
fn a_piece_moves_and_goes_as_one_character() {
    let mut b = with_piece();
    assert_eq!(b.full_text(), "Look: one\ntwo\nthree thanks");
    let (start, end) = (6, 6 + "[3 lines]".len());
    assert_eq!(b.prev_grapheme(end), start);
    assert_eq!(b.next_grapheme(start), end);
    assert_eq!(b.prev_word(end), start);
    assert_eq!(b.next_word(start), end);
    b.move_to(start + 6);
    assert_eq!(
        b.selection(),
        end..end,
        "a caret inside goes to the nearer edge"
    );
    b.move_to(start + 1);
    assert_eq!(b.selection(), start..start);
    b.set_selection(2, start + 2);
    assert_eq!(b.selection(), 2..end, "a selection takes it whole");
    assert_eq!(b.word_range_at(start + 4), start..end);
    // Typed letters, then the piece behind them: the letters go first, the piece in a step of
    // its own.
    b.move_to(end);
    b.insert("!", EditKind::Typing);
    b.move_to(end);
    b.backspace();
    assert_eq!(b.text(), "Look: ! thanks");
    assert!(b.pieces().is_empty());
    assert_eq!(b.full_text(), "Look: ! thanks");
    b.undo();
    assert_eq!(
        b.full_text(),
        "Look: one\ntwo\nthree! thanks",
        "undo brings it back"
    );
    assert_eq!(b.pieces().len(), 1);
    b.move_to(start);
    b.delete();
    assert_eq!(b.text(), "Look: ! thanks");
}

/// What touches part of a piece takes all of it, and leaves nothing that reads as its label:
/// typing over half of it, a word deleted into it, an input method's range across it.
#[test]
fn an_edit_across_a_piece_takes_it_whole() {
    let mut b = with_piece();
    b.set_selection(3, 9);
    b.insert("k", EditKind::Typing);
    assert_eq!(b.text(), "Look thanks");
    assert_eq!(b.full_text(), "Look thanks");
    let mut b = with_piece();
    b.move_to(15);
    b.delete_word_left();
    assert_eq!(b.text(), "Look:  thanks");
    let mut b = with_piece();
    b.replace(Some(8..20), "x", EditKind::Typing);
    assert_eq!(b.text(), "Look: xks");
    assert!(b.pieces().is_empty());
}

/// Text typed before a piece moves it along; copied, a selection gives what its pieces stand
/// for.
#[test]
fn a_piece_moves_with_the_text_and_copies_as_its_paste() {
    let mut b = with_piece();
    b.move_to(0);
    b.insert("So. ", EditKind::Typing);
    assert_eq!(b.pieces()[0].range, 10..19);
    assert_eq!(b.full_text(), "So. Look: one\ntwo\nthree thanks");
    b.select_all();
    assert_eq!(b.selected_full(), "So. Look: one\ntwo\nthree thanks");
    b.set_selection(0, 4);
    assert_eq!(b.selected_full(), "So. ");
}

/// Unfolded, a piece's paste takes its place word for word, the caret kept where it was in the
/// text around; undo folds it again.
#[test]
fn a_piece_unfolds_in_place_and_undo_folds_it_again() {
    let mut b = with_piece();
    let end = b.len();
    assert_eq!(
        b.pieces_to_unfold(),
        vec![0],
        "none beside the caret: every one"
    );
    assert_eq!(b.unfold(0), Some(6..19));
    assert_eq!(b.text(), "Look: one\ntwo\nthree thanks");
    assert_eq!(b.selection().end, end - 9 + 13);
    assert!(b.pieces().is_empty());
    b.undo();
    assert_eq!(b.text(), "Look: [3 lines] thanks");
    assert_eq!(b.pieces().len(), 1);
    b.redo();
    assert_eq!(b.text(), "Look: one\ntwo\nthree thanks");
}

/// A text loaded folded shows each fold as its chip; a fold that does not stand for its place
/// (another text, across another) stays unfolded: the whole text is there either way.
#[test]
fn a_text_loads_folded_and_never_loses_what_a_bad_fold_stood_for() {
    let full = "see abc\ndef and xyz\nuvw end";
    let fold = |range: std::ops::Range<usize>, text: &str| Fold {
        range,
        label: "[p]".into(),
        text: text.into(),
    };
    let mut b = EditBuffer::new("");
    b.set_text_folded(
        full,
        vec![
            fold(4..11, "abc\ndef"),
            fold(16..23, "not this"),
            fold(5..9, "bc\nd"),
        ],
    );
    assert_eq!(b.text(), "see [p] and xyz\nuvw end");
    assert_eq!(b.pieces().len(), 1);
    assert_eq!(b.full_text(), full);
    assert!(!b.can_undo());
}

/// An unfold asked with a selection takes the pieces it touches; with a caret, the one before
/// it, else the one after; elsewhere, every one. Several unfold in one undo step.
#[test]
fn an_unfold_acts_on_the_pieces_beside_the_caret_or_selected() {
    let mut b = EditBuffer::new("");
    b.insert_piece("[1]", "one\none\none".into());
    b.insert(" mid ", EditKind::Other);
    b.insert_piece("[2]", "two\ntwo\ntwo".into());
    assert_eq!(b.pieces_to_unfold(), vec![1], "the one before the caret");
    b.move_to(0);
    assert_eq!(b.pieces_to_unfold(), vec![0], "the one after it");
    b.move_to(5);
    assert_eq!(b.pieces_to_unfold(), vec![0, 1], "none beside: every one");
    b.select_all();
    let ixs = b.pieces_to_unfold();
    assert_eq!(b.unfold_all(&ixs), Some(0..11));
    assert_eq!(b.text(), "one\none\none mid two\ntwo\ntwo");
    b.undo();
    assert_eq!(b.text(), "[1] mid [2]", "one step");
    assert_eq!(b.pieces().len(), 2);
}

/// An input method's composition over part of a piece takes it whole, as an edit does.
#[test]
fn a_composition_across_a_piece_takes_it_whole() {
    let mut b = with_piece();
    b.replace_and_mark(Some(8..17), "ni", None);
    assert_eq!(b.text(), "Look: nihanks");
    assert!(b.pieces().is_empty());
    assert_eq!(b.marked(), Some(6..8));
}

/// A long text's undo steps stay under their bound in bytes: the oldest go.
#[test]
fn the_history_stays_under_its_bound_in_bytes() {
    let big = "x".repeat(UNDO_BYTES / 2 + 1);
    let mut b = EditBuffer::new(big.clone());
    b.insert("a", EditKind::Other);
    b.insert("b", EditKind::Other);
    b.insert("c", EditKind::Other);
    assert!(b.undo());
    assert!(
        !b.undo(),
        "one step of a text this long is all the bound holds"
    );
}

/// Dragged and dropped, the selection moves (copied with Ctrl) in one undo step and ends selected
/// where it landed; dropped on itself, it does nothing.
#[test]
fn a_dragged_selection_moves_or_copies_in_one_step() {
    let mut b = EditBuffer::new("one two three");
    b.set_selection(0, 4);
    assert_eq!(b.drop_selection(8, false), Some(4..8));
    assert_eq!(b.text(), "two one three");
    assert_eq!(b.selection(), 4..8);
    assert!(b.undo());
    assert_eq!(b.text(), "one two three");
    assert_eq!(b.selection(), 0..4, "undone, the selection is back");
    assert!(!b.undo(), "one step");
    b.set_selection(8, 13);
    assert_eq!(b.drop_selection(0, false), Some(0..5));
    assert_eq!(b.text(), "threeone two ");

    let mut b = EditBuffer::new("one two");
    b.set_selection(0, 3);
    assert_eq!(b.drop_selection(7, true), Some(7..10));
    assert_eq!(b.text(), "one twoone");

    let mut b = EditBuffer::new("one two");
    b.set_selection(0, 3);
    assert_eq!(b.drop_selection(2, false), None);
    assert_eq!(b.drop_selection(3, false), None, "a move to its own edge");
    assert_eq!(b.text(), "one two");
    assert!(!b.can_undo());
    assert_eq!(b.drop_selection(3, true), Some(3..6), "a copy at its edge");
    assert_eq!(b.text(), "oneone two");
    assert_eq!(b.drop_selection(4, true), None, "a copy inside itself");
}

/// While an input method composes, nothing drops: the range it writes would move under it.
#[test]
fn nothing_drops_while_an_input_method_composes() {
    let mut b = EditBuffer::new("one two");
    b.set_selection(7, 7);
    b.replace_and_mark(None, "ni", None);
    b.set_selection(0, 3);
    assert_eq!(b.drop_selection(6, false), None);
    assert_eq!(b.text(), "one twoni");
    assert_eq!(b.marked(), Some(7..9));
}

/// A dropped selection takes its folded pastes along; a copy shares their texts.
#[test]
fn a_dropped_selection_takes_its_pieces() {
    let mut b = with_piece();
    b.set_selection(0, 15);
    assert_eq!(b.drop_selection(22, false), Some(7..22));
    assert_eq!(b.text(), " thanksLook: [3 lines]");
    assert_eq!(b.pieces()[0].range, 13..22);
    assert_eq!(b.full_text(), " thanksLook: one\ntwo\nthree");

    let mut b = with_piece();
    b.set_selection(6, 15);
    assert_eq!(b.drop_selection(0, true), Some(0..9));
    assert_eq!(b.text(), "[3 lines]Look: [3 lines] thanks");
    let ranges: Vec<_> = b.pieces().iter().map(|p| p.range.clone()).collect();
    assert_eq!(ranges, vec![0..9, 15..24]);
    assert!(std::rc::Rc::ptr_eq(
        &b.pieces()[0].text,
        &b.pieces()[1].text
    ));
}
#[test]
fn utf16_round_trip() {
    let text = "a\u{1F600}é";
    assert_eq!(offset_to_utf16(text, 5), 3);
    assert_eq!(offset_from_utf16(text, 3), 5);
    assert_eq!(offset_from_utf16(text, offset_to_utf16(text, 7)), 7);
}
