//! What part of a conversation the terminal holds: its end, by default, and what the reader
//! scrolls up to. A message far above that (a search hit, "Go to a message") opens in a window
//! around it instead: loading everything in between would hold a million messages to show one
//! (AGENTS.md §8: what a conversation takes is bounded by what is read, not by its age). Newer
//! messages load as the reader goes down, and the end comes back on "Go to bottom", a message
//! sent, or a copy of the last reply. What was loaded shows until the page that replaces it
//! comes: nothing flashes. In the terminal's own scrollback, never a window: the message alone is
//! asked, written once, and the end stays loaded.

use std::collections::BTreeMap;

use alpaa_engine::Root;

use super::{App, Asked, PAGE, Scroll};
use crate::port::Port;

/// A message further than this above what is loaded opens a window around it.
const FAR: u64 = 2 * PAGE;

/// What waits for the end to come back (it was asked under a window).
// Copy: a tag, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterEnd {
    /// The last reply, copied (Alt+C).
    Copy,
    /// The last reply, quoted in the composer (`/quote`).
    Quote,
}

/// The page that opens conversation `count` long on message `index` (none: its end): from a
/// quarter page before it, through the end when that is near, else a window of a page.
pub(super) fn opening(index: Option<u64>, count: u64) -> Asked {
    let end = count.saturating_sub(PAGE);
    match index {
        Some(i) if i < end => {
            let from = i.saturating_sub(PAGE / 4);
            if end - i <= FAR {
                Asked {
                    from,
                    to: count,
                    replaces: None,
                }
            } else {
                let to = (i + PAGE).min(count);
                Asked {
                    from,
                    to,
                    replaces: Some((to < count).then_some(to)),
                }
            }
        }
        _ => Asked {
            from: end,
            to: count,
            replaces: None,
        },
    }
}

impl<P: Port> App<P> {
    /// Loads what message `index` of conversation `id` needs to show (`App::reveal`, the thread
    /// opened): the messages between it and what is loaded when it is close above, else a window
    /// around it; in the terminal's own scrollback, the message alone.
    pub(super) fn load_around(&mut self, id: &str, index: u64) {
        let inline = self.layout.inline();
        let Some(t) = self.threads.get_mut(id) else {
            return;
        };
        let below = t.loaded_to.is_some_and(|to| index >= to);
        if index >= t.loaded_from && !below {
            return;
        }
        if inline {
            t.finding = Some(index);
            self.port.load(id, index, index + 1);
            return;
        }
        let count = t.count.unwrap_or(0);
        let from = index.saturating_sub(PAGE / 4);
        if !below && t.loaded_from - index <= FAR {
            if t.loading_older || t.asked.is_some() {
                return;
            }
            t.loading_older = true;
            // Under a window, only the page asked is taken in.
            if t.detached() {
                t.asked = Some(Asked {
                    from,
                    to: t.loaded_from,
                    replaces: None,
                });
            }
            self.port.load(id, from, t.loaded_from);
            return;
        }
        let to = (index + PAGE).min(count);
        t.asked = Some(Asked {
            from,
            to,
            replaces: Some((to < count).then_some(to)),
        });
        // Held where the message comes, never following an end that is not loaded.
        t.scroll = Scroll {
            follow: false,
            ..Scroll::default()
        };
        self.port.load(id, from, to);
    }

    /// The end of conversation `id` loaded again in place of a window around a far message (the
    /// reader asked for the end, sent a message, or the scrollback took over).
    pub fn back_to_end(&mut self, id: &str) {
        let Some(t) = self.threads.get_mut(id) else {
            return;
        };
        let back = matches!(
            t.asked,
            Some(Asked {
                replaces: Some(None),
                ..
            })
        );
        if !t.detached() || back {
            return;
        }
        // The message it was opened for is left behind: nothing moves the view to it later.
        t.reveal = None;
        let count = t.count.unwrap_or(0);
        let from = count.saturating_sub(PAGE);
        t.asked = Some(Asked {
            from,
            to: count,
            replaces: Some(None),
        });
        self.port.load(id, from, count);
    }

    /// Loads the page of messages after a window's last one (the reader came near its end).
    pub fn load_newer(&mut self) {
        // Nothing comes below a selection being made.
        if self.selection.is_some_and(|s| s.held) {
            return;
        }
        let Some(id) = self.current.as_deref() else {
            return;
        };
        let Some(t) = self.threads.get_mut(id) else {
            return;
        };
        let Some(to) = t.loaded_to else {
            return;
        };
        if t.asked.is_some() {
            return;
        }
        t.asked = Some(Asked {
            from: to,
            to: to + PAGE,
            replaces: None,
        });
        self.port.load(id, to, to + PAGE);
    }

    /// A page of conversation `id` from `from`: the message the scrollback looks for; the page
    /// asked (in place of what was loaded, when it replaces it); or any page while the end is
    /// loaded and nothing replaces it.
    pub(super) fn take_page(&mut self, id: &str, from: u64, roots: Vec<Root>) {
        let Some(t) = self.threads.get_mut(id) else {
            return;
        };
        if t.finding == Some(from) {
            t.finding = None;
            // Kept apart: the scrollback writes it once, the end stays as it is loaded.
            t.found = Some(
                roots
                    .into_iter()
                    .map(|r| (r.i, r))
                    .collect::<BTreeMap<_, _>>(),
            );
            return;
        }
        if !t.takes(from) {
            return;
        }
        let asked = t.asked.filter(|a| a.from == from);
        if asked.is_some() {
            t.asked = None;
        }
        if let Some(Asked {
            replaces: Some(end),
            ..
        }) = asked
        {
            t.roots.clear();
            t.window += 1;
            t.loaded_from = from;
            t.loaded_to = end;
        }
        t.loading_older = false;
        let upto = asked.map_or(u64::MAX, |a| a.to);
        for r in roots.into_iter().filter(|r| r.i < upto) {
            t.roots.insert(r.i, r);
        }
        t.loaded_from = t.loaded_from.min(from);
        let count = t.count.unwrap_or(0);
        // A window's next page: the window reaches further, and once at the end, it follows
        // what is logged.
        if let (
            Some(end),
            Some(Asked {
                replaces: None, to, ..
            }),
        ) = (t.loaded_to, asked)
        {
            let end = end.max(to);
            t.loaded_to = (end < count).then_some(end);
        }
        // Back at the end: what was logged while the page was read, and missed, comes too.
        let next = t.roots.keys().next_back().map_or(from, |k| k + 1);
        let missed = (asked.is_some() && !t.detached() && next < count).then_some(next);
        t.rebuild();
        if let Some(next) = missed {
            self.port.load(id, next, count);
        }
        // What waited for the end: done now.
        if !self.threads.get(id).is_some_and(|t| t.held())
            && let Some((of, then)) = self.after_end.take()
        {
            match (of == id, then) {
                (true, AfterEnd::Copy) => self.copy_last_reply(),
                (true, AfterEnd::Quote) => self.quote_reply(),
                (false, _) => {}
            }
        }
    }

    /// The thread opened again (a client relinked): the page asked, or the message looked for,
    /// that may have been lost with the former host, asked again (taking it twice is the same).
    pub(super) fn ask_again(&mut self, id: &str) {
        let Some(t) = self.threads.get(id) else {
            return;
        };
        if let Some(a) = t.asked {
            self.port.load(id, a.from, a.to);
        }
        if let Some(i) = t.finding {
            self.port.load(id, i, i + 1);
        }
    }

    /// Under a window, `then` waits for the end to come back (asked now); else it is done now.
    /// Says whether it waits.
    pub(super) fn after_the_end(&mut self, then: AfterEnd) -> bool {
        let Some(id) = self.current.clone() else {
            return false;
        };
        if !self.threads.get(&id).is_some_and(|t| t.held()) {
            return false;
        }
        self.back_to_end(&id);
        // Owned: the id waits with the gesture for the page.
        self.after_end = Some((id, then));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_far_from_the_end_opens_a_window_and_a_near_one_the_end() {
        let end = Asked {
            from: 800,
            to: 1000,
            replaces: None,
        };
        assert_eq!(opening(None, 1000), end);
        assert_eq!(opening(Some(900), 1000), end, "in the last page");
        assert_eq!(
            opening(Some(500), 1000),
            Asked {
                from: 450,
                to: 1000,
                replaces: None
            },
            "close enough: through the end"
        );
        assert_eq!(
            opening(Some(100), 1000),
            Asked {
                from: 50,
                to: 300,
                replaces: Some(Some(300))
            }
        );
    }
}
