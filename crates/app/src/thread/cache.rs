//! Rendered replies, kept across switches within a bound: going back to a conversation does not
//! parse its replies again, and the memory they take stays bounded (AGENTS.md §8).

use std::collections::{HashMap, VecDeque};

/// Replies kept for the conversations not shown, at most; the conversation shown keeps those of
/// the messages it holds.
pub(super) const OTHERS: usize = 1_500;

/// What is kept, by conversation and by first message.
pub(super) struct Cache<V> {
    by: HashMap<String, HashMap<u64, V>>,
    /// The conversations left, the least recently shown first.
    order: VecDeque<String>,
    shown: Option<String>,
    /// Entries of the conversations not shown.
    others: usize,
    bound: usize,
}

impl<V> Cache<V> {
    pub fn new(bound: usize) -> Self {
        Cache {
            by: HashMap::new(),
            order: VecDeque::new(),
            shown: None,
            others: 0,
            bound,
        }
    }

    fn len_of(&self, id: &str) -> usize {
        self.by.get(id).map_or(0, HashMap::len)
    }

    /// Another conversation is shown: the one left joins the others, and those left longest ago
    /// go past the bound.
    pub fn show(&mut self, id: Option<&str>) {
        if self.shown.as_deref() == id {
            return;
        }
        if let Some(left) = self.shown.take() {
            self.others += self.len_of(&left);
            self.order.push_back(left);
        }
        if let Some(id) = id {
            self.order.retain(|o| o != id);
            self.others -= self.len_of(id).min(self.others);
            self.shown = Some(id.to_string());
        }
        while self.others > self.bound {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            let n = self.by.remove(&old).map_or(0, |m| m.len());
            self.others -= n.min(self.others);
        }
    }

    pub fn get(&self, first: u64) -> Option<&V> {
        self.by.get(self.shown.as_deref()?)?.get(&first)
    }

    pub fn insert(&mut self, first: u64, value: V) {
        if let Some(id) = &self.shown {
            self.by.entry(id.clone()).or_default().insert(first, value);
        }
    }

    pub fn remove(&mut self, first: u64) {
        if let Some(map) = self.shown.as_ref().and_then(|id| self.by.get_mut(id)) {
            map.remove(&first);
        }
    }

    /// Keeps, in the conversation shown, the entries `keep` says yes to.
    pub fn retain(&mut self, mut keep: impl FnMut(u64, &V) -> bool) {
        if let Some(map) = self.shown.as_ref().and_then(|id| self.by.get_mut(id)) {
            map.retain(|first, v| keep(*first, v));
        }
    }

    /// The entries of the conversation shown.
    pub fn shown(&self) -> impl Iterator<Item = (u64, &V)> {
        self.shown
            .as_ref()
            .and_then(|id| self.by.get(id))
            .into_iter()
            .flat_map(|m| m.iter().map(|(k, v)| (*k, v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversations_left_longest_ago_go_past_the_bound() {
        let mut c = Cache::new(3);
        c.show(Some("a"));
        c.insert(1, 'a');
        c.insert(2, 'a');
        c.show(Some("b"));
        c.insert(1, 'b');
        c.insert(2, 'b');
        assert_eq!(c.get(1), Some(&'b'));
        // Back to a: its replies are still there.
        c.show(Some("a"));
        assert_eq!(c.get(2), Some(&'a'));
        // Showing c leaves a and b aside, four replies: b, left longest ago, goes.
        c.show(Some("c"));
        c.show(Some("a"));
        assert_eq!(c.get(1), Some(&'a'));
        c.show(Some("b"));
        assert_eq!(c.get(1), None, "b went past the bound");
        // The one shown keeps everything it holds, whatever the bound.
        for k in 0..10 {
            c.insert(k, 'b');
        }
        c.remove(3);
        c.retain(|k, _| k < 8);
        assert_eq!(c.shown().count(), 7);
    }
}
