//! The badge on a1pa's button in the taskbar: what calls the user back, seen without opening the
//! window. It counts the conversations of the list, never the sub-agents in their tracks (what
//! waits for the user in a child rises to its parent, as in the list), each by its most pressing
//! state (`alpaa_engine::sections::Urgent`), and shows a count: how many wait for the user, on a
//! disc in the warning's color, else how many finished unseen (a failure counts too), on a light
//! disc. A conversation at work brings nothing. Its words (each count) go with it, for a screen
//! reader.
//!
//! On Windows, the overlay icon of the window's button (`windows`). While a capture or a script
//! runs, nothing reaches the system, as for the notifications (`crate::notify`): the badge goes
//! to the script's log instead, unless `A1PA_NOTIFY_REAL` asks for the real one.

#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod windows;

use std::fmt::Write as _;

use alpaa_engine::sections::Urgent;
use gpui::Window;

use crate::strings as s;

/// How many conversations of the list wait for the user, failed or finished unseen, each
/// counted once, by its most pressing state.
// Copy: three counts, the last one kept to see whether the next one changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub waiting: usize,
    pub failed: usize,
    pub finished: usize,
}

/// What the badge shows: a count, in the tone of the most pressing.
// Copy: two small values, handed to the badge's thread and kept as the one it wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badge {
    pub tone: Tone,
    /// The count drawn, from 1 to `Badge::MOST` (drawn "9+").
    pub figure: u8,
}

impl Badge {
    /// The highest figure: past 9, the badge says "9+".
    pub const MOST: u8 = 10;
}

/// The badge's color: what its count is of.
// Copy: a plain choice, part of `Badge`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Conversations wait for the user: the warning's color.
    Waiting,
    /// Turns ended unseen, finished or failed: light.
    Finished,
}

impl Tally {
    /// The tally of conversations whose most pressing states are `urgents`.
    pub fn of(urgents: impl IntoIterator<Item = Option<Urgent>>) -> Tally {
        let mut tally = Tally::default();
        for urgent in urgents {
            match urgent {
                Some(Urgent::Waiting) => tally.waiting += 1,
                Some(Urgent::Failed) => tally.failed += 1,
                Some(Urgent::Unseen) => tally.finished += 1,
                // At work: not finished yet, and nothing asked of the user.
                Some(Urgent::Working) | None => {}
            }
        }
        tally
    }

    /// The badge shown, none when nothing calls the user back: what waits for the user first,
    /// else what ended unseen.
    pub fn badge(self) -> Option<Badge> {
        let (tone, count) = if self.waiting > 0 {
            (Tone::Waiting, self.waiting)
        } else {
            (Tone::Finished, self.failed + self.finished)
        };
        // In range by the min: from 1 to `Badge::MOST`.
        let figure = u8::try_from(count.min(usize::from(Badge::MOST))).ok()?;
        (figure > 0).then_some(Badge { tone, figure })
    }

    /// The badge's words, the parts at zero left out.
    pub fn said(self) -> String {
        // Allocated: the words handed to the system, written into one string, made only when
        // the badge changes (a borrow cannot hold the counts put in the texts).
        let mut said = String::new();
        for (n, one, many) in [
            (
                self.waiting,
                s::badge_waiting_one(),
                s::badge_waiting_many(),
            ),
            (self.failed, s::badge_failed_one(), s::badge_failed_many()),
            (
                self.finished,
                s::badge_finished_one(),
                s::badge_finished_many(),
            ),
        ] {
            if n == 0 {
                continue;
            }
            if !said.is_empty() {
                said.push_str(", ");
            }
            match many.split_once("{n}") {
                Some((before, after)) if n > 1 => {
                    // Written in place: a `String` takes it without failing.
                    let _ = write!(said, "{before}{n}{after}");
                }
                _ => said.push_str(one),
            }
        }
        said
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

/// The window's button shows `tally` (nothing when none calls the user back).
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
    fn a_conversation_counts_once_by_its_most_pressing_state() {
        let tally = Tally::of([
            Some(Urgent::Waiting),
            Some(Urgent::Unseen),
            Some(Urgent::Failed),
            Some(Urgent::Unseen),
            Some(Urgent::Working),
            None,
        ]);
        assert_eq!(
            tally,
            Tally {
                waiting: 1,
                failed: 1,
                finished: 2,
            }
        );
    }

    #[test]
    fn the_badge_says_each_count_in_words_the_ones_at_zero_left_out() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
        let said = |waiting, failed, finished| {
            Tally {
                waiting,
                failed,
                finished,
            }
            .said()
        };
        assert_eq!(
            said(2, 0, 1),
            "2 conversations wait for your answer, 1 conversation finished, not seen yet"
        );
        assert_eq!(said(0, 3, 0), "3 failures not seen yet");
        assert_eq!(said(0, 0, 0), "");
    }

    #[test]
    fn the_badge_counts_what_waits_for_the_user_first_then_what_ended_unseen() {
        let badge = |waiting, failed, finished| {
            Tally {
                waiting,
                failed,
                finished,
            }
            .badge()
        };
        let shown = |tone, figure| Some(Badge { tone, figure });
        assert_eq!(badge(2, 3, 3), shown(Tone::Waiting, 2));
        // A failure ended too: it counts with the finishes.
        assert_eq!(badge(0, 1, 3), shown(Tone::Finished, 4));
        assert_eq!(badge(0, 4, 8), shown(Tone::Finished, Badge::MOST));
        // Only at work: the button stays bare.
        assert_eq!(Tally::of([Some(Urgent::Working)]).badge(), None);
    }
}
