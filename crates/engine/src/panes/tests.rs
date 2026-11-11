//! The panes' rules and their file (`panes`).

use super::*;

fn convs(p: &Panes) -> Vec<&str> {
    p.slots()
        .iter()
        .map(|s| s.conv.as_deref().unwrap_or(""))
        .collect()
}

fn with(ids: &[&str]) -> Panes {
    let mut p = Panes::default();
    for id in ids {
        p.open(id.to_string(), None);
    }
    p
}

/// Opened beside: two side by side, then a third alone on the bottom row, a fourth makes the
/// square; the one opened is where the user types. A fifth takes the active pane's place.
#[test]
fn panes_open_beside_up_to_a_square_and_a_fifth_replaces() {
    let mut p = Panes::default();
    p.show(Some("a".into()));
    p.open("b".into(), None);
    assert_eq!((convs(&p), p.active()), (vec!["a", "b"], 1));
    p.open("c".into(), None);
    assert_eq!(convs(&p), ["a", "b", "c"]);
    assert!(!p.wide_top, "the third alone on the bottom row");
    p.open("d".into(), None);
    assert_eq!((convs(&p), p.active()), (vec!["a", "b", "c", "d"], 3));
    p.activate(1);
    p.open("e".into(), None);
    assert_eq!(
        convs(&p),
        ["a", "e", "c", "d"],
        "the fifth in the active pane"
    );
    assert_eq!((p.len(), p.active()), (4, 1));
}

/// Dragged to a side: the new pane goes there, as the layouts allow.
#[test]
fn a_conversation_dragged_to_a_side_opens_there() {
    let mut p = with(&["a"]);
    p.open("b".into(), Some(Edge::Left));
    assert_eq!(convs(&p), ["b", "a"]);
    p.open("c".into(), Some(Edge::Top));
    assert_eq!(convs(&p), ["c", "b", "a"]);
    assert!(p.wide_top, "alone on the top row");
    p.open("d".into(), Some(Edge::Left));
    assert_eq!(convs(&p), ["d", "c", "b", "a"]);
    let mut p = with(&["a", "b", "c"]);
    p.open("d".into(), Some(Edge::Left));
    assert_eq!(convs(&p), ["a", "b", "d", "c"]);
}

/// A conversation is open once: showing or opening it again goes to its pane.
#[test]
fn a_conversation_is_open_once() {
    let mut p = with(&["a", "b", "c"]);
    p.activate(0);
    p.open("c".into(), None);
    assert_eq!((p.len(), p.active()), (3, 2));
    p.activate(0);
    p.show(Some("b".into()));
    assert_eq!((convs(&p), p.active()), (vec!["a", "b", "c"], 1));
    p.show(Some("z".into()));
    assert_eq!(convs(&p), ["a", "z", "c"], "else in the active pane");
    p.put(0, "c".into());
    assert_eq!((convs(&p), p.active()), (vec!["a", "z", "c"], 2));
    p.put(0, "y".into());
    assert_eq!((convs(&p), p.active()), (vec!["y", "z", "c"], 0));
}

/// Closing: never the last pane; a square left by one keeps the lone pane on the row it
/// left; Undo puts it back where it was, or beside if the others changed meanwhile.
#[test]
fn a_pane_closes_and_comes_back_where_it_was() {
    let mut p = with(&["a", "b", "c", "d"]);
    let keys: Vec<u64> = p.slots().iter().map(|s| s.key).collect();
    let closed = p.close(1).unwrap();
    assert_eq!(convs(&p), ["a", "c", "d"]);
    assert!(p.wide_top, "the top row keeps one pane");
    // The others keep their keys: their views stay with them.
    assert_eq!(p.slots()[1].key, keys[2]);
    p.reopen(closed);
    assert_eq!((convs(&p), p.active()), (vec!["a", "b", "c", "d"], 1));
    assert!(!p.wide_top, "back to the square");
    let closed = p.close(3).unwrap();
    assert!(!p.wide_top);
    p.close(0);
    assert_eq!(convs(&p), ["b", "c"]);
    p.reopen(closed);
    assert_eq!(
        convs(&p),
        ["b", "c", "d"],
        "beside the panes as they are now"
    );
    let mut one = with(&["a"]);
    assert_eq!(one.close(0), None, "the last pane stays");
    // Its conversation to the trash: the pane goes (and comes back with it), or the last one
    // shows nothing.
    let mut p = with(&["a", "b"]);
    let gone = p.forget("a").unwrap();
    assert_eq!(convs(&p), ["b"]);
    p.reopen(gone);
    assert_eq!(convs(&p), ["a", "b"]);
    p.forget("a");
    assert_eq!(p.forget("b"), None);
    assert_eq!(p.current(), None);
    assert_eq!(p.len(), 1);
}

/// Three panes: the one alone on its row goes to the other row from the palette, the one
/// where the user types staying so.
#[test]
fn the_lone_pane_goes_to_the_other_row() {
    let mut p = with(&["a", "b", "c"]);
    p.activate(1);
    assert!(p.flip_row());
    assert_eq!((convs(&p), p.wide_top), (vec!["c", "a", "b"], true));
    assert_eq!(p.current().map(String::as_str), Some("b"));
    p.activate(1);
    assert!(p.flip_row());
    assert_eq!((convs(&p), p.wide_top), (vec!["a", "b", "c"], false));
    assert_eq!(p.current().map(String::as_str), Some("a"));
    assert!(
        !with(&["a", "b"]).flip_row(),
        "only three panes have a lone one"
    );
}

/// The active pane stays the same one when another before it closes.
#[test]
fn the_active_pane_follows_a_close_before_it() {
    let mut p = with(&["a", "b", "c"]);
    p.activate(2);
    p.close(0);
    assert_eq!(p.current().map(String::as_str), Some("c"));
    p.close(1);
    assert_eq!(p.current().map(String::as_str), Some("b"));
}

/// The grid: two columns, the lone row at the top or the bottom, the square; splits kept off
/// the edges.
#[test]
fn the_panes_make_a_grid() {
    let mut p = with(&["a", "b", "c"]);
    p.set_x(250);
    p.set_y(990);
    assert_eq!(p.y, 1000 - LEAST);
    p.set_y(600);
    let near = |r: Rect, (x, y, w, h): (f32, f32, f32, f32)| {
        [r.x - x, r.y - y, r.w - w, r.h - h]
            .iter()
            .all(|d| d.abs() < 1e-6)
    };
    let r = p.rects();
    assert!(near(r[2], (0., 0.6, 1., 0.4)), "{r:?}");
    assert!(near(r[1], (0.25, 0., 0.75, 0.6)), "{r:?}");
    p.wide_top = true;
    assert!(near(p.rects()[0], (0., 0., 1., 0.6)));
    p.open("d".into(), None);
    let r = p.rects();
    assert!(near(r[3], (0.25, 0.6, 0.75, 0.4)), "{r:?}");
}

/// The layout survives a restart; a single pane writes nothing; a conversation gone leaves its
/// place to the others.
#[test]
fn the_layout_is_kept_and_nothing_for_one_pane() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("panes.json");
    let book = PaneBook::load(dir.path(), Saver::inline());
    let mut p = with(&["a", "b", "c"]);
    p.activate(1);
    p.set_x(400);
    book.set(p.layout());
    let kept = PaneBook::load(dir.path(), Saver::inline()).kept().unwrap();
    let back = Panes::from_layout(kept.clone(), |_| true);
    assert_eq!(
        (convs(&back), back.active(), back.x),
        (vec!["a", "b", "c"], 1, 400)
    );
    let without_b = Panes::from_layout(kept, |id| id != "b");
    assert_eq!((convs(&without_b), without_b.active()), (vec!["a", "c"], 0));
    book.set(with(&["a"]).layout());
    assert!(!file.exists(), "one pane: no byte");
    assert_eq!(
        Panes::from_layout(Layout(vec!["x".into()], 0, 500, 500, false), |_| false),
        Panes::default()
    );
}
