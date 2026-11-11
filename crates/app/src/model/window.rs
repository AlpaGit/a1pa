//! What part of a conversation the app holds. Its end, by default, and what the reader scrolls up
//! to. A search hit far above that opens a window around it instead: loading everything in
//! between would hold a million messages to show one (AGENTS.md §8: a conversation costs its
//! view, not its age). Newer messages then load as the reader scrolls down, and going to the end
//! (the button, a message sent) brings the end back. Pages far from what is read are given back,
//! the end too when the reader went far up: a window then holds what is read.

use gpui::Context;

use super::{Change, Model, PAGE, Thread};

/// A hit further than this above what is loaded opens a window around it.
const JUMP: u64 = 2 * PAGE;
/// Messages kept around what is read once pages are given back.
pub const KEEP: u64 = 3 * PAGE;
/// Messages a thread may hold before pages far from what is read are given back.
pub const HOLD: usize = (4 * PAGE) as usize;

impl Thread {
    /// The page above what is loaded, if one may be asked for now.
    pub(super) fn older_page(&mut self) -> Option<(u64, u64)> {
        if !self.opened || self.loaded_from == 0 || self.loading_older.is_some() {
            return None;
        }
        let to = self.loaded_from;
        let from = to.saturating_sub(PAGE);
        self.loading_older = Some(from);
        Some((from, to))
    }

    /// What message `index` needs to be shown: the messages between it and what is loaded when
    /// it is close above, else a window around it.
    pub(super) fn window_around(&mut self, index: u64) -> Option<(u64, u64)> {
        if !self.opened {
            return None;
        }
        let count = self.count.unwrap_or(0);
        let below = self.loaded_to.is_some_and(|to| index >= to);
        if index >= self.loaded_from && !below {
            return None;
        }
        let from = index.saturating_sub(PAGE / 4);
        if !below && self.loaded_from - index <= JUMP {
            if self.loading_older.is_some() {
                return None;
            }
            self.loading_older = Some(from);
            return Some((from, self.loaded_from));
        }
        let to = (index + PAGE).min(count);
        start(self, from, (to < count).then_some(to));
        Some((from, to))
    }

    /// The page after a window, as the reader nears its end.
    pub(super) fn newer_page(&mut self) -> Option<(u64, u64)> {
        let (Some(to), None, false) = (self.loaded_to, self.loading_newer, self.replacing) else {
            return None;
        };
        let end = (to + PAGE).min(self.count.unwrap_or(0));
        self.loading_newer = Some(end);
        Some((to, end))
    }

    /// Back to the conversation's end, from a window.
    pub(super) fn end_page(&mut self) -> Option<(u64, u64)> {
        self.loaded_to?;
        let count = self.count.unwrap_or(0);
        let from = count.saturating_sub(PAGE);
        start(self, from, None);
        Some((from, count))
    }

    /// Gives back the pages far from message `around` (what is read; `u64::MAX`: the end), once
    /// the thread holds more than `HOLD` messages: it keeps `KEEP` around it, cut where items
    /// start. The end given back, the thread holds a window. Says whether anything went.
    pub(super) fn unload(&mut self, around: u64) -> bool {
        if self.replacing || self.roots.len() <= HOLD {
            return false;
        }
        let (Some(&lo), Some(&last)) = (self.roots.keys().next(), self.roots.keys().next_back())
        else {
            return false;
        };
        let to = around
            .saturating_sub(KEEP / 2)
            .max(lo)
            .saturating_add(KEEP)
            .min(last + 1);
        let from = to.saturating_sub(KEEP).max(lo);
        let front = self.items.partition_point(|it| it.first() < from);
        let back = self.items.partition_point(|it| it.first() < to);
        let mut changed = false;
        if back < self.items.len() && back > front {
            self.drop_back(back);
            changed = true;
        }
        if front > 0 && front < self.items.len() {
            self.drop_front(front);
            changed = true;
        }
        changed
    }
}

impl Model {
    /// Loads the page of messages of conversation `id` (a pane's) before the first one loaded.
    pub fn load_older(&mut self, id: Option<&str>) {
        let Some(id) = id else {
            return;
        };
        if let Some(t) = self.threads.get_mut(id)
            && let Some((from, to)) = t.older_page()
        {
            self.engine.load(id, from, to);
        }
    }

    /// Loads what message `index` of conversation `id` needs to be shown.
    pub fn load_around(&mut self, id: Option<&str>, index: u64) {
        let Some(id) = id else {
            return;
        };
        if let Some(t) = self.threads.get_mut(id)
            && let Some((from, to)) = t.window_around(index)
        {
            self.engine.load(id, from, to);
        }
    }

    /// Loads the page after a window of conversation `id`, as the reader nears its end.
    pub fn load_newer(&mut self, id: Option<&str>) {
        let Some(id) = id else {
            return;
        };
        if let Some(t) = self.threads.get_mut(id)
            && let Some((from, to)) = t.newer_page()
        {
            self.engine.load(id, from, to);
        }
    }

    /// Back to the end of conversation `id`, from a window: what is shown, sent and written is
    /// there.
    pub fn back_to_end(&mut self, id: Option<&str>) {
        let Some(id) = id else {
            return;
        };
        if let Some(t) = self.threads.get_mut(id)
            && let Some((from, to)) = t.end_page()
        {
            self.engine.load(id, from, to);
        }
    }

    /// Gives back the pages of conversation `id` (a pane's) that are far from message `around`,
    /// what the reader reads (`u64::MAX`: its end).
    pub fn unload(&mut self, id: Option<&str>, around: u64, cx: &mut Context<Model>) {
        let Some(id) = id else {
            return;
        };
        if self.threads.get_mut(id).is_some_and(|t| t.unload(around)) {
            // Owned: the event names the conversation.
            cx.emit(Change::Thread(id.to_string()));
            cx.notify();
        }
    }
}

/// The thread holds `from..to` from now on (`None`: to its end), nothing of it loaded yet: what
/// it held stays shown until the first page comes (`Thread::page`).
pub(super) fn start(t: &mut Thread, from: u64, to: Option<u64>) {
    t.replacing = true;
    t.loaded_from = from;
    t.loaded_to = to;
    t.loading_older = Some(from);
    t.loading_newer = None;
}

/// Whether a page of messages belongs to what the thread holds: it touches it. A page asked
/// for before the thread moved elsewhere (a window opened, the end brought back, pages given
/// back) is dropped: kept, it would leave a gap in the conversation.
/// `span`: the first and last message of the page (None: an empty page).
pub(super) fn belongs(t: &Thread, span: Option<(u64, u64)>) -> bool {
    let Some((first, last)) = span else {
        return true;
    };
    last + 1 >= t.loaded_from && t.loaded_to.is_none_or(|to| first <= to)
}

/// After a page came: where the window ends now (the conversation's end reached: none).
pub(super) fn arrived(t: &mut Thread, from: u64) {
    if let (Some(to), Some(end)) = (t.loaded_to, t.loading_newer)
        && from == to
    {
        t.loading_newer = None;
        let count = t.count.unwrap_or(0);
        t.loaded_to = (end < count).then_some(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_page_never_leaves_a_gap() {
        let mut t = Thread {
            count: Some(1_000_000),
            ..Thread::default()
        };
        // A window around message 1 000 opened: the end, asked for when the conversation
        // opened, comes late and is dropped.
        start(&mut t, 950, Some(1_200));
        assert!(!belongs(&t, Some((999_800, 999_999))));
        assert!(belongs(&t, Some((950, 1_199))));
        // Older and newer pages touch it.
        assert!(belongs(&t, Some((750, 949))));
        assert!(belongs(&t, Some((1_200, 1_399))));
        // Back at the end: the window's page, come late, is dropped.
        start(&mut t, 999_800, None);
        assert!(!belongs(&t, Some((950, 1_199))));
        assert!(belongs(&t, Some((999_800, 999_999))));
        assert!(belongs(&t, None));
    }

    #[test]
    fn a_window_grows_until_the_end() {
        let mut t = Thread {
            count: Some(1_000),
            ..Thread::default()
        };
        start(&mut t, 100, Some(500));
        t.loading_newer = Some(700);
        arrived(&mut t, 500);
        assert_eq!(t.loaded_to, Some(700));
        t.loading_newer = Some(1_000);
        arrived(&mut t, 700);
        assert_eq!(
            t.loaded_to, None,
            "the end reached: the thread is live again"
        );
    }
}
