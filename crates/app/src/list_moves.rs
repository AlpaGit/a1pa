//! Page Up, Page Down, Home and End in a list driven from the keyboard (the conversations, the
//! settings' index, the palette, the model picker), as in every list on Windows: a page moves
//! the cursor by what the list shows less one row, and stops at the ends.

use gpui::Pixels;

/// A move of a list's cursor by more than a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    First,
    Last,
    PageUp,
    PageDown,
}

/// How many rows of `row` height a list `height` tall shows, one at least.
pub fn rows_in(height: Pixels, row: Pixels) -> usize {
    match row > Pixels::ZERO {
        // A count of whole rows, small and positive.
        true => (height / row).floor().max(1.) as usize,
        false => 1,
    }
}

/// The farthest row a page reaches from row `at` (down, or up), `shown` tall: the rows from
/// `at` to it fit in what the list shows, so the row the cursor leaves stays in sight; a row
/// at least, when there is one.
fn reach(
    at: usize,
    len: usize,
    shown: Pixels,
    height: &impl Fn(usize) -> Pixels,
    down: bool,
) -> usize {
    let mut used = height(at);
    let mut k = at;
    loop {
        let next = match down {
            true if k + 1 < len => k + 1,
            false if k > 0 => k - 1,
            _ => return k,
        };
        used += height(next);
        if used > shown && k != at {
            return k;
        }
        k = next;
    }
}

/// Where the cursor goes from row `at` among `len`, on move `m`, in a list `shown` tall whose
/// rows are `height` tall each (with the room up to the next): the nearest row it can stop at
/// (`stops`) in the move's way, never past the ends; None, it stays.
pub fn moved(
    at: usize,
    len: usize,
    shown: Pixels,
    height: impl Fn(usize) -> Pixels,
    m: Move,
    stops: impl Fn(usize) -> bool,
) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let at = at.min(last);
    let first_from = |from: usize| (from..len).find(|&k| stops(k));
    let last_to = |to: usize| (0..=to).rev().find(|&k| stops(k));
    let to = match m {
        Move::First => first_from(0),
        Move::Last => last_to(last),
        // The farthest row a page reaches, else the first one past it.
        Move::PageDown => {
            let reach = reach(at, len, shown, &height, true);
            (at + 1..=reach)
                .rev()
                .find(|&k| stops(k))
                .or_else(|| first_from(reach))
        }
        Move::PageUp => {
            let reach = reach(at, len, shown, &height, false);
            (reach..at).find(|&k| stops(k)).or_else(|| last_to(reach))
        }
    }?;
    (to != at).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    /// A page moves by what shows less one row, stops at the ends, and passes the rows the
    /// cursor does not stop at (a section's title); Home and End reach the first and last.
    #[test]
    fn pages_and_ends_move_the_cursor_as_a_list_does() {
        let all = |_: usize| true;
        let row = |_: usize| px(20.);
        // Five rows in sight.
        let five = px(100.);
        assert_eq!(moved(0, 20, five, row, Move::PageDown, all), Some(4));
        assert_eq!(moved(18, 20, five, row, Move::PageDown, all), Some(19));
        assert_eq!(
            moved(19, 20, five, row, Move::PageDown, all),
            None,
            "at the end"
        );
        assert_eq!(moved(10, 20, five, row, Move::PageUp, all), Some(6));
        assert_eq!(moved(2, 20, five, row, Move::PageUp, all), Some(0));
        assert_eq!(moved(7, 20, five, row, Move::First, all), Some(0));
        assert_eq!(moved(7, 20, five, row, Move::Last, all), Some(19));
        // Rows 0 and 4 are titles: the cursor passes them.
        let rows = |k: usize| k != 0 && k != 4;
        assert_eq!(moved(5, 20, five, row, Move::First, rows), Some(1));
        assert_eq!(moved(1, 20, five, row, Move::PageDown, rows), Some(5));
        assert_eq!(
            moved(3, 20, px(40.), row, Move::PageDown, rows),
            Some(5),
            "past a title"
        );
        assert_eq!(
            moved(1, 20, five, row, Move::PageUp, rows),
            None,
            "nothing above"
        );
        assert_eq!(
            moved(0, 0, five, row, Move::Last, all),
            None,
            "an empty list"
        );
    }

    /// A taller row (a message found, on two lines) takes the room of more than one: a page
    /// reaches no row out of sight, and a row taller than the list still moves the cursor.
    #[test]
    fn a_page_measures_the_rows_it_shows() {
        let all = |_: usize| true;
        let rows = |k: usize| match k {
            1 => px(50.),
            _ => px(20.),
        };
        assert_eq!(moved(0, 20, px(100.), rows, Move::PageDown, all), Some(2));
        assert_eq!(moved(3, 20, px(100.), rows, Move::PageUp, all), Some(1));
        assert_eq!(moved(0, 20, px(30.), rows, Move::PageDown, all), Some(1));
    }

    #[test]
    fn a_list_shows_its_whole_rows_and_one_at_least() {
        assert_eq!(rows_in(px(100.), px(32.)), 3);
        assert_eq!(rows_in(px(10.), px(32.)), 1);
        assert_eq!(rows_in(px(100.), px(0.)), 1);
    }
}
