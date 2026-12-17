//! What ended while the user looked elsewhere, the same in every interface: a turn at work that
//! finished, or failed, in a conversation the interface did not show to the user then (or while
//! its link to the engine was down). Its list marks it until the conversation is seen. Kept in
//! memory by each interface: zero bytes on disk, each knowing what it showed.
//!
//! The user can also mark a conversation unread by hand ("Mark as unread"): the mark comes back,
//! with no notification, and stays until the user opens the conversation, even while it shows.

use std::collections::{HashMap, HashSet};

/// How a turn the user did not see ended.
// Copy: a tag, read by value for each row drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    Finished,
    Failed,
}

/// The conversations whose last turn ended unseen.
#[derive(Debug, Default)]
pub struct Seen {
    ended: HashMap<String, Unseen>,
    /// The conversations at work when the link to the engine went, until its catch-up says
    /// which of them still are (a client of the host: `LinkState::CaughtUp`).
    away: HashSet<String>,
    /// The conversations marked unread by hand: only opening them takes the mark away (a look at
    /// the one shown does not).
    by_hand: HashSet<String>,
}

impl Seen {
    /// A client's link to the engine is new: the conversations at work before it wait for the
    /// catch-up that follows. Added to those of a link lost before its catch-up came.
    pub fn relinked(&mut self, at_work: impl Iterator<Item = String>) {
        self.away.extend(at_work);
    }

    /// No catch-up will say what ended: this front end runs the engine now, or its link reached
    /// another run of the host, which cut the turns of the former one (it resumes them, or says
    /// so in their conversations).
    pub fn forget_away(&mut self) {
        self.away.clear();
    }

    /// The catch-up came: each conversation at work before the link and not now (`now` gives
    /// None for one still at work, else whether a failure is said of it) ended while the link
    /// was down, marked as `ended` says.
    pub fn caught_up(&mut self, now: impl Fn(&str) -> Option<bool>, looking: Option<&str>) {
        for id in std::mem::take(&mut self.away) {
            if let Some(failed) = now(&id) {
                self.ended(&id, failed, looking);
            }
        }
    }

    /// A turn of `id` ended (it was at work), failed or not, while the user looked at `looking`
    /// (None: at nothing, the interface hidden or on another page): marked unless it is `id`. A
    /// failure stays a failure until seen.
    pub fn ended(&mut self, id: &str, failed: bool, looking: Option<&str>) {
        if looking == Some(id) {
            return;
        }
        match self.ended.get_mut(id) {
            Some(was) => {
                if failed {
                    *was = Unseen::Failed;
                }
            }
            None => {
                let now = if failed {
                    Unseen::Failed
                } else {
                    Unseen::Finished
                };
                // Owned: kept until the conversation is seen (an id, once per conversation).
                self.ended.insert(id.to_string(), now);
            }
        }
    }

    /// A failure said after its turn ended unseen: the mark becomes a failure's. Nothing for a
    /// conversation not marked (a failure replayed to an interface that joins ends no turn).
    pub fn failed(&mut self, id: &str) {
        if let Some(was) = self.ended.get_mut(id) {
            *was = Unseen::Failed;
        }
    }

    /// Marks conversation `id` unread by hand: its mark comes back (a failure's when `failed`,
    /// the conversation showing one), and stays until it is opened.
    pub fn mark(&mut self, id: &str, failed: bool) {
        let now = if failed {
            Unseen::Failed
        } else {
            Unseen::Finished
        };
        // Owned: kept until the conversation is opened (an id in each set, once per mark). A
        // failure the conversation shows now is its mark, over one that said it ended.
        self.ended
            .entry(id.to_string())
            .and_modify(|u| {
                if failed {
                    *u = Unseen::Failed;
                }
            })
            .or_insert(now);
        self.by_hand.insert(id.to_string());
    }

    /// Whether conversation `id` was marked unread by hand (a look does not take its mark away).
    pub fn by_hand(&self, id: &str) -> bool {
        self.by_hand.contains(id)
    }

    /// Looked at: its mark goes, unless the user marked it unread by hand.
    /// True when a mark went (the views that show it follow).
    pub fn looked(&mut self, id: &str) -> bool {
        !self.by_hand.contains(id) && self.ended.remove(id).is_some()
    }

    /// How conversation `id`'s last turn ended, if unseen.
    pub fn of(&self, id: &str) -> Option<Unseen> {
        self.ended.get(id).copied()
    }

    /// The most telling mark of `ids` (a failure first).
    pub fn worst<T: AsRef<str>>(&self, ids: impl Iterator<Item = T>) -> Option<(T, Unseen)> {
        ids.filter_map(|id| self.of(id.as_ref()).map(|u| (id, u)))
            .min_by_key(|(_, u)| *u != Unseen::Failed)
    }

    /// The first conversation of `ids` with a turn ended unseen.
    pub fn first<'a>(&self, mut ids: impl Iterator<Item = &'a str>) -> Option<&'a str> {
        ids.find(|id| self.ended.contains_key(*id))
    }

    /// Each conversation marked, and how its turn ended.
    pub fn iter(&self) -> impl Iterator<Item = (&String, Unseen)> {
        self.ended.iter().map(|(id, u)| (id, *u))
    }

    /// Opened by the user: its mark goes, even one put by hand.
    pub fn clear(&mut self, id: &str) {
        self.ended.remove(id);
        self.by_hand.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_ended_elsewhere_is_marked_a_failure_first_until_seen() {
        let mut s = Seen::default();
        s.ended("a", false, Some("a"));
        assert_eq!(s.of("a"), None, "ended where the user looked");
        s.ended("a", false, None);
        assert_eq!(s.of("a"), Some(Unseen::Finished), "the interface hidden");
        s.ended("b", true, Some("a"));
        s.ended("b", false, Some("a"));
        assert_eq!(
            s.of("b"),
            Some(Unseen::Failed),
            "a failure stays one until seen"
        );
        let ids = ["a".to_string(), "b".to_string()];
        assert_eq!(s.worst(ids.iter()).map(|(id, _)| id.as_str()), Some("b"));
        assert_eq!(s.first(["x", "a", "b"].into_iter()), Some("a"));
        s.clear("b");
        assert_eq!(s.of("b"), None);
    }

    /// A turn that ends while a client's link is down is marked once the catch-up of the next
    /// link says it no longer works; one still at work, or one cut by a host that went, is not.
    #[test]
    fn a_turn_ended_while_the_link_was_down_is_marked_at_the_catch_up() {
        let mut s = Seen::default();
        s.relinked(["a", "b", "c"].map(String::from).into_iter());
        // A link lost before its catch-up: what was at work then still waits.
        s.relinked(std::iter::empty());
        let now = |id: &str| match id {
            "a" => Some(false),
            "b" => None,
            _ => Some(true),
        };
        s.caught_up(now, Some("x"));
        assert_eq!(s.of("a"), Some(Unseen::Finished));
        assert_eq!(s.of("b"), None, "still at work");
        assert_eq!(s.of("c"), Some(Unseen::Failed));
        // Once only: the next catch-up has nothing left of this link.
        s.clear("a");
        s.caught_up(now, None);
        assert_eq!(s.of("a"), None);
        s.relinked(["a"].map(String::from).into_iter());
        s.forget_away();
        s.caught_up(now, None);
        assert_eq!(s.of("a"), None, "hosting: no catch-up to wait for");
    }

    /// A conversation marked unread by hand keeps its mark while it is looked at, a failure's
    /// when it shows one, an earlier failure kept; opening it takes the mark away. A look says
    /// whether a mark went (the list and the badge follow it).
    #[test]
    fn a_mark_put_by_hand_stays_until_the_conversation_is_opened() {
        let mut s = Seen::default();
        s.mark("a", false);
        assert!(!s.looked("a"));
        assert_eq!(s.of("a"), Some(Unseen::Finished));
        s.clear("a");
        assert_eq!(s.of("a"), None);
        s.looked("a");
        s.mark("b", true);
        assert_eq!(s.of("b"), Some(Unseen::Failed));
        s.ended("c", true, None);
        s.mark("c", false);
        assert_eq!(
            s.of("c"),
            Some(Unseen::Failed),
            "a failure unseen stays one"
        );
        s.clear("c");
        s.ended("c", false, None);
        assert!(s.looked("c"), "a mark of a turn goes with a look");
        assert_eq!(s.of("c"), None);
        assert!(!s.looked("c"), "nothing left to go");
    }
}
