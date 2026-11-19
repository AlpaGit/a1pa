//! Going from one conversation to another: picking one, a new one, a branch, the next or the
//! previous one, the N-th of the list, back and forth through those shown, and the last reply
//! copied.

use gpui::{Context, Window};

use super::sidebar::SideRow;
use super::{Page, Workspace};

/// The conversations shown before and after, as a browser keeps pages.
#[derive(Default)]
pub(super) struct History {
    back: Vec<String>,
    forward: Vec<String>,
}

impl History {
    /// Kept at most each way.
    const KEPT: usize = 50;

    /// The user went from `from` to `to`: `from` is the way back, the way forward is gone.
    pub(super) fn visit(&mut self, from: Option<&str>, to: &str) {
        let Some(from) = from.filter(|f| *f != to) else {
            return;
        };
        self.back.push(from.to_string());
        if self.back.len() > Self::KEPT {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// Of `members` (one family's branches), the one shown last before the one shown now.
    pub(super) fn last_of<'a>(&self, members: &'a [String]) -> Option<&'a String> {
        self.back
            .iter()
            .rev()
            .find_map(|id| members.iter().find(|m| *m == id))
    }

    /// One step back (or forward) from `current`: the nearest conversation still there.
    pub(super) fn step(
        &mut self,
        back: bool,
        current: Option<&str>,
        there: impl Fn(&str) -> bool,
    ) -> Option<String> {
        let (from, to) = if back {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        while let Some(id) = from.pop() {
            if there(&id) && Some(id.as_str()) != current {
                if let Some(c) = current {
                    to.push(c.to_string());
                }
                return Some(id);
            }
        }
        None
    }
}

impl Workspace {
    pub(super) fn select(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.from_analytics = None;
        let from = self.model.read(cx).current.clone();
        self.history.visit(from.as_deref(), id);
        self.show_conversation(id, window, cx);
    }

    /// The Analytics page, its conversations ranked by `rank` (the palette).
    pub(super) fn analytics_ranked(
        &mut self,
        rank: alpaa_engine::timing::Rank,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Shown already, it stays: `show` closes the page it is asked for again.
        if self.page != Page::Analytics {
            self.show(Page::Analytics, window, cx);
        }
        self.spend.update(cx, |s, cx| s.set_rank(rank, cx));
    }

    /// Back (Alt+Left) or forward (Alt+Right) through the conversations shown; back from a
    /// conversation opened from the Analytics, the Analytics as they were.
    pub(super) fn navigate(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (current, list) = {
            let m = self.model.read(cx);
            (m.current.clone(), m.list.clone())
        };
        if back
            && self.page == Page::Thread
            && self.from_analytics.is_some()
            && self.from_analytics == current
        {
            self.from_analytics = None;
            self.show(Page::Analytics, window, cx);
            return;
        }
        self.from_analytics = None;
        let there = |id: &str| list.iter().any(|m| m.id == id && m.trashed.is_none());
        if let Some(id) = self.history.step(back, current.as_deref(), there) {
            self.show_conversation(&id, window, cx);
        }
    }

    /// Ctrl+N: the N-th conversation of the list, as the list shows it.
    pub(super) fn open_nth(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // Copied: the conversation opens past the borrow of the list. The branch shown, where
        // the user types or in another pane, else the newest.
        let id = self
            .side_rows
            .iter()
            .filter_map(|r| match r {
                SideRow::Conversation(f) => Some(f),
                _ => None,
            })
            .nth(n.saturating_sub(1))
            .map(|f| {
                model
                    .shown_member(&f.members)
                    .unwrap_or(&f.latest.id)
                    .clone()
            });
        if let Some(id) = id {
            self.select(&id, window, cx);
        }
    }

    fn show_conversation(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        // Leaving the conversation leaves its title's field: the name typed is kept.
        self.keep_rename(cx);
        // The side question was beside the conversation left: it closes (kept in the engine).
        if self.model.read(cx).current.as_deref() != Some(id) {
            self.close_side(cx);
            self.close_fresh(cx);
        }
        self.close_import();
        self.close_export();
        self.model.update(cx, |m, cx| m.select(id, cx));
        self.page = Page::Thread;
        // In a narrow window the list made room for the choice; the conversation takes it back.
        self.sidebar_narrow = false;
        // Shown in the pane that showed it already, else in the active one: its composer.
        self.follow_panes(window, cx);
        self.follow_pairing(cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        cx.notify();
    }

    pub(super) fn new_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        self.keep_rename(cx);
        self.close_side(cx);
        self.close_fresh(cx);
        self.close_import();
        self.close_export();
        // An empty conversation already shown is reused: no pile of empty ones.
        let reuse = {
            let m = self.model.read(cx);
            m.thread().is_some_and(|t| t.count.unwrap_or(0) == 0) && m.current.is_some()
        };
        if !reuse {
            self.model.update(cx, |m, cx| {
                m.new_conversation(cx);
            });
        }
        self.page = Page::Thread;
        self.follow_panes(window, cx);
        self.follow_pairing(cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        cx.notify();
    }

    /// `sent`: the message, and the other models it also goes to (each on a branch of its own).
    /// `edit`: the message is the user's edit, its words and chips, which come back if no branch
    /// is made (a new answer to a question has nothing typed to give back, its message's files
    /// stay with it).
    pub(super) fn branch(
        &mut self,
        id: &str,
        first: u64,
        sent: (alpaa_engine::conversations::Out, Vec<alpaa_core::Pick>),
        edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (out, also) = sent;
        // Its message comes into view at the top, as one just sent. Copied: the branch takes
        // one, the other comes back to the field if no branch is made.
        let branch = self.model.update(cx, |m, _| {
            if edit {
                m.branch_edit(id, first, out.clone())
            } else {
                m.branch(id, first, out.text.clone())
            }
        });
        match branch {
            Some(branch) => {
                // The edit on each other model picked, after its own: the first version among
                // them is the conversation's model's.
                self.model.update(cx, |m, _| {
                    for pick in also {
                        // Copied: each branch is posted its own message.
                        m.branch_edit_to(id, first, out.clone(), pick);
                    }
                });
                self.select(&branch, window, cx)
            }
            // None made (its conversation went meanwhile, or no host answered a terminal): the
            // edit comes back as it was typed, never lost (AGENTS.md §3, principle 6).
            None if !edit => self.notify(crate::strings::branch_not_made_again(), None, cx),
            None => {
                // The id copied: the composer keeps the edit under it.
                let left = crate::composer::LeftEdit {
                    conversation: id.to_string(),
                    first,
                    text: out.text,
                    files: out.files,
                };
                self.composer.update(cx, |c, cx| c.edit_again(left, cx));
                self.notify(crate::strings::branch_not_made(), None, cx);
            }
        }
    }

    pub(super) fn step(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let mut families = self.model.read(cx).families();
        // A room is no row of the list: previous and next never stop on one.
        families.retain(|f| f.latest.room.is_none());
        if families.is_empty() {
            return;
        }
        let current = self.model.read(cx).current.clone();
        let at = current.and_then(|c| families.iter().position(|f| f.members.contains(&c)));
        let next = match at {
            Some(at) => (at as isize + delta).rem_euclid(families.len() as isize) as usize,
            // From a room shown alone: the first conversation, the last going back.
            None if delta < 0 => families.len() - 1,
            None => 0,
        };
        let id = families[next].latest.id.clone();
        self.select(&id, window, cx);
    }

    pub(super) fn copy_last_reply(&mut self, cx: &mut Context<Self>) {
        let last = self.model.read(cx).thread().and_then(|t| {
            t.items.iter().rev().find_map(|i| match i {
                crate::model::Item::Agent { text, .. } => Some(text.to_string()),
                _ => None,
            })
        });
        if let Some(t) = last {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Back and forth as a browser: a new visit drops the way forward, a conversation gone is
    /// skipped.
    #[test]
    fn back_and_forth_through_the_conversations_shown() {
        let mut h = History::default();
        let all = |_: &str| true;
        h.visit(None, "a");
        h.visit(Some("a"), "b");
        h.visit(Some("b"), "c");
        h.visit(Some("c"), "c");
        assert_eq!(h.step(true, Some("c"), all).as_deref(), Some("b"));
        assert_eq!(h.step(true, Some("b"), all).as_deref(), Some("a"));
        assert_eq!(h.step(true, Some("a"), all), None, "nothing before");
        assert_eq!(h.step(false, Some("a"), all).as_deref(), Some("b"));
        // A new visit from b: c is no longer ahead.
        h.visit(Some("b"), "d");
        assert_eq!(h.step(false, Some("d"), all), None);
        // b went to the trash: back from d skips it.
        let not_b = |id: &str| id != "b";
        assert_eq!(h.step(true, Some("d"), not_b).as_deref(), Some("a"));
    }
}
