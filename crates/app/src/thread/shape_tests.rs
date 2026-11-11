use super::*;

/// Items starting at these messages (what they hold does not matter to the rows).
fn items(firsts: &[u64]) -> Vec<Item> {
    firsts
        .iter()
        .map(|&first| Item::Steps {
            first,
            last: first,
            activity: Default::default(),
        })
        .collect()
}

#[derive(Clone, Default)]
struct S {
    firsts: Vec<u64>,
    note: Option<u64>,
    anchor: Option<u64>,
    live: bool,
    failure: bool,
}

impl S {
    fn of(firsts: &[u64]) -> S {
        S {
            firsts: firsts.to_vec(),
            ..S::default()
        }
    }
}

fn shape<'a>(s: &S, items: &'a [Item]) -> Shape<'a> {
    Shape {
        items,
        note: s.note,
        anchor: s.anchor,
        elsewhere: false,
        live: s.live,
        decisions: false,
        failure: s.failure,
    }
}

fn built(s: &S) -> Vec<Row> {
    let items = items(&s.firsts);
    let mut rows = Rows::default();
    rows.build(&shape(s, &items));
    rows.rows.into_iter().collect()
}

/// Updates the rows of `old` to `new`; checks they are those built from scratch, and that the
/// splices bring the list's old rows to the new ones, each old row kept where it is now
/// (`replaced`: rows allowed to change in place). Returns the splices and the messages gone.
fn step(old: &S, new: &S, replaced: &[usize]) -> (Vec<Splice>, Vec<u64>) {
    let old_items = items(&old.firsts);
    let mut rows = Rows::default();
    rows.build(&shape(old, &old_items));
    let mut list: Vec<Option<Row>> = rows.rows.iter().copied().map(Some).collect();
    let new_items = items(&new.firsts);
    let (splices, gone) = rows.update(&shape(new, &new_items));
    let want = built(new);
    assert_eq!(rows.rows.iter().copied().collect::<Vec<_>>(), want);
    for (range, count) in &splices {
        list.splice(range.clone(), std::iter::repeat_n(None, *count));
    }
    assert_eq!(list.len(), want.len(), "splices {splices:?}");
    for (k, (shown, want)) in list.iter().zip(&want).enumerate() {
        if let Some(shown) = shown {
            assert!(
                shown == want || replaced.contains(&k),
                "row {k}: {shown:?} kept where {want:?} is, splices {splices:?}"
            );
        }
    }
    (splices, gone)
}

#[test]
fn a_page_above_is_inserted_there() {
    let old = S::of(&[200, 205, 210]);
    let new = S::of(&[0, 5, 200, 205, 210]);
    assert_eq!(step(&old, &new, &[]).0, vec![(0..0, 2)]);
}

#[test]
fn a_message_whose_start_comes_with_a_page_above_keeps_its_row() {
    // Message 198 began above what was loaded: its row (shown from 200) is the same one.
    let old = S::of(&[200, 205, 210]);
    let new = S::of(&[0, 5, 198, 205, 210]);
    let (splices, gone) = step(&old, &new, &[2]);
    assert_eq!(splices, vec![(0..0, 2)]);
    assert_eq!(gone, vec![200]);
    // The only row shown, too.
    let (splices, gone) = step(&S::of(&[200]), &S::of(&[0, 5, 198]), &[2]);
    assert_eq!(splices, vec![(0..0, 2)]);
    assert_eq!(gone, vec![200]);
}

#[test]
fn messages_logged_at_the_end_come_after_the_others() {
    let old = S {
        live: true,
        ..S::of(&[0, 5])
    };
    let new = S {
        live: true,
        ..S::of(&[0, 5, 10])
    };
    assert_eq!(step(&old, &new, &[]).0, vec![(2..2, 1)]);
    // The reply logged, the turn over: the reply comes, the live row goes.
    let done = S::of(&[0, 5, 10, 11]);
    assert_eq!(step(&new, &done, &[]).0, vec![(3..4, 1)]);
}

#[test]
fn what_the_turn_gets_changes_no_row() {
    let old = S {
        anchor: Some(10),
        live: true,
        ..S::of(&[0, 5, 10])
    };
    let new = S {
        anchor: Some(10),
        failure: true,
        ..S::of(&[0, 5, 10, 11, 14])
    };
    assert!(step(&old, &new, &[]).0.is_empty());
    let items = items(&new.firsts);
    assert_eq!(
        shape(&new, &items).turn(),
        vec![Row::Item(10), Row::Item(11), Row::Item(14), Row::Failure]
    );
}

#[test]
fn a_new_turn_leaves_the_last_one_above_it() {
    let old = S {
        anchor: Some(10),
        ..S::of(&[0, 5, 10, 11])
    };
    let new = S {
        anchor: Some(20),
        live: true,
        ..S::of(&[0, 5, 10, 11, 20])
    };
    assert_eq!(step(&old, &new, &[]).0, vec![(2..3, 3)]);
}

#[test]
fn pages_given_back_leave_the_rows_read() {
    let old = S {
        live: true,
        ..S::of(&[0, 5, 10, 15, 20])
    };
    // The top given back: the rows read keep their place.
    let top = S {
        live: true,
        ..S::of(&[10, 15, 20])
    };
    let (splices, gone) = step(&old, &top, &[]);
    assert_eq!(splices, vec![(0..2, 0)]);
    assert_eq!(gone, vec![0, 5]);
    // The end given back (a window): what was written there goes with it.
    let window = S::of(&[0, 5, 10]);
    assert_eq!(step(&old, &window, &[]).0, vec![(3..6, 0)]);
}

#[test]
fn the_switch_line_comes_where_it_happened_and_moves() {
    let old = S::of(&[0, 5]);
    let noted = S {
        note: Some(10),
        ..S::of(&[0, 5])
    };
    assert_eq!(step(&old, &noted, &[]).0, vec![(2..2, 1)]);
    let answered = S {
        note: Some(10),
        ..S::of(&[0, 5, 10])
    };
    assert_eq!(built(&answered)[2], Row::Note(10));
    assert_eq!(step(&noted, &answered, &[]).0, vec![(3..3, 1)]);
    // Another switch later: the line moves to it.
    let moved = S {
        note: Some(20),
        ..S::of(&[0, 5, 10, 20])
    };
    assert_eq!(step(&answered, &moved, &[]).0, vec![(2..3, 0), (3..3, 2)]);
    // In the turn, the line is drawn by the turn's row.
    let turn = S {
        note: Some(20),
        anchor: Some(10),
        ..S::of(&[0, 5, 10, 20])
    };
    let items = items(&turn.firsts);
    assert_eq!(
        shape(&turn, &items).turn(),
        vec![Row::Item(10), Row::Note(20), Row::Item(20)]
    );
}

#[test]
fn a_window_elsewhere_replaces_every_row() {
    let old = S {
        live: true,
        ..S::of(&[900, 905])
    };
    let new = S::of(&[100, 105, 110]);
    let (splices, gone) = step(&old, &new, &[]);
    assert_eq!(splices, vec![(0..3, 3)]);
    assert_eq!(gone, vec![900, 905]);
}

#[test]
fn a_message_is_found_in_its_row() {
    let s = S {
        note: Some(7),
        anchor: Some(10),
        ..S::of(&[0, 5, 10, 11])
    };
    let items = items(&s.firsts);
    let mut rows = Rows::default();
    rows.build(&shape(&s, &items));
    // Rows: 0, 5, the note before 7, the turn from 10.
    assert_eq!(rows.row_of(0), Some(0));
    assert_eq!(rows.row_of(4), Some(0));
    assert_eq!(rows.row_of(6), Some(1));
    assert_eq!(rows.row_of(8), Some(2));
    assert_eq!(rows.row_of(12), Some(3));
    assert_eq!(rows.get(3), Some(Row::Turn));
}
