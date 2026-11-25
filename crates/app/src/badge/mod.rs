//! The badge on a1pa's button in the taskbar: what waits for the user, seen without opening the
//! window. It counts the conversations of the list that wait for the user (a question its agent
//! waits on, an approval, a failure only the user can fix, a blocked goal, a turn out of usage
//! that waits for its limit's reset), each one a row the list marks and keeps in sight, never
//! the sub-agents in their
//! tracks (what waits for the user in a child rises to its parent, as in the list), and shows
//! that count on a disc in the warning's color. A conversation at work, finished or failed
//! unseen brings nothing: only what asks for the user's attention calls them back (the user's
//! choice of 2026-11-19). Its words go with it, for a screen reader.
//!
//! On Windows, the overlay icon of the window's button (`windows`). While a capture or a script
//! runs, nothing reaches the system, as for the notifications (`crate::notify`): the badge goes
//! to the script's log instead, unless `A1PA_NOTIFY_REAL` asks for the real one.

#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod windows;

use gpui::Window;

use crate::strings as s;

/// How many conversations of the list wait for the user, each counted once.
// Copy: one count, the last one kept to see whether the next one changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub waiting: usize,
}

/// What the badge shows: a count.
// Copy: one small value, handed to the badge's thread and kept as the one it wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badge {
    /// The count drawn, from 1 to `Badge::MOST` (drawn "9+").
    pub figure: u8,
}

impl Badge {
    /// The highest figure: past 9, the badge says "9+".
    pub const MOST: u8 = 10;
}

impl Tally {
    /// The tally of conversations, each saying whether it waits on the user.
    pub fn of(waits: impl IntoIterator<Item = bool>) -> Tally {
        Tally {
            waiting: waits.into_iter().filter(|w| *w).count(),
        }
    }

    /// The badge shown, none when nothing waits for the user.
    pub fn badge(self) -> Option<Badge> {
        // In range by the min: from 1 to `Badge::MOST`.
        let figure = u8::try_from(self.waiting.min(usize::from(Badge::MOST))).ok()?;
        (figure > 0).then_some(Badge { figure })
    }

    /// The badge's words, empty when nothing waits.
    pub fn said(self) -> String {
        // Allocated: the words handed to the system, made only when the badge changes (a
        // borrow cannot hold the count put in the text).
        match self.waiting {
            0 => String::new(),
            1 => s::badge_waiting_one().to_owned(),
            n => s::badge_waiting_many().replace("{n}", &n.to_string()),
        }
    }
}

/// The window's button is watched from its start: the badge goes on once the taskbar says the
/// button is made, and back on whenever it is made again.
pub fn watch(window: &Window) {
    if !reaches_system() {
        return;
    }
    #[cfg(windows)]
    windows::watch(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// Whether the badge reaches the system: not while a capture or a script runs, unless
/// `A1PA_NOTIFY_REAL` asks for it.
fn reaches_system() -> bool {
    !crate::notify::scripted() || std::env::var_os("A1PA_NOTIFY_REAL").is_some()
}

/// The window's button shows `tally` (nothing when none waits for the user).
pub fn show(window: &Window, tally: Tally) {
    if crate::notify::scripted() {
        // Allocated: the log's line, in a capture only.
        crate::notify::logged(&format!("badge: {:?}: {}", tally.badge(), tally.said()));
    }
    if !reaches_system() {
        return;
    }
    #[cfg(windows)]
    windows::show(window, tally);
    // TEMP: the Dock's badge on macOS, the launcher's count on Linux (waits for: the user's go)
    #[cfg(not(windows))]
    let _ = (window, tally);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_counts_what_waits_up_to_nine_and_more() {
        assert_eq!(
            Tally::of([true, false, true]).badge(),
            Some(Badge { figure: 2 })
        );
        assert_eq!(Tally::of([false, false]).badge(), None);
        assert_eq!(
            Tally { waiting: 14 }.badge(),
            Some(Badge {
                figure: Badge::MOST
            })
        );
    }

    #[test]
    fn the_badge_says_its_count_in_words() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
        let said = |waiting| Tally { waiting }.said();
        assert_eq!(said(1), "1 conversation waits for your answer");
        assert_eq!(said(3), "3 conversations wait for your answer");
        assert_eq!(said(0), "");
    }
}
