//! The models a conversation ran on lately, to go back to one in a keystroke: the one shown
//! first, then each it changed from, the latest first (read from its marks, `marks`: nothing
//! more is written). A key goes round them, another the other way; going round holds the list
//! it started from, so a press after a press goes on instead of swapping two models back and
//! forth. Shared by every interface; each keeps its own `Cycle`.

use alpaa_core::Pick;

use crate::Engine;
use crate::marks::Mark;

/// A connector and one of its models.
pub type ModelKey = (String, String);

/// The models `current` and `marks` say the conversation ran on, the latest first, each once.
pub fn recent(marks: &[Mark], current: &Pick) -> Vec<ModelKey> {
    let mut list: Vec<ModelKey> = vec![(current.connector.clone(), current.model.clone())];
    for m in marks.iter().rev() {
        for key in [&m.to, &m.from] {
            if !list.contains(key) {
                list.push(key.clone());
            }
        }
    }
    list
}

/// Going round a conversation's recent models.
#[derive(Clone, Debug, Default)]
pub struct Cycle {
    conversation: String,
    list: Vec<ModelKey>,
    at: usize,
}

impl Cycle {
    /// The model to go to from `current` in conversation `id`, the next (or, `back`, the one
    /// before) in the list taken when going round began: the same list while each press lands
    /// where the last one went, else `fresh()` again. None: no other model to go to.
    pub fn step(
        &mut self,
        id: &str,
        current: &Pick,
        fresh: impl FnOnce() -> Vec<ModelKey>,
        back: bool,
    ) -> Option<ModelKey> {
        let here = (current.connector.clone(), current.model.clone());
        let going_on = self.conversation == id && self.list.get(self.at) == Some(&here);
        if !going_on {
            self.list = fresh();
            // The model shown is where going round starts, even when its connector is gone
            // from the list: the first press goes to the latest other one.
            if !self.list.contains(&here) {
                self.list.insert(0, here.clone());
            }
            self.conversation = id.to_string();
            self.at = self.list.iter().position(|k| *k == here).unwrap_or(0);
        }
        let n = self.list.len();
        if n < 2 {
            return None;
        }
        self.at = if back {
            (self.at + n - 1) % n
        } else {
            (self.at + 1) % n
        };
        self.list.get(self.at).cloned()
    }
}

impl Engine {
    /// Conversation `id`'s recent models (`recent`), keeping those whose connector is still
    /// set up.
    pub fn recent_models(&self, id: &str) -> Vec<ModelKey> {
        let Some(current) = self.inner.pick_of(id) else {
            return Vec::new();
        };
        let marks = self
            .inner
            .convs
            .lock()
            .get(id)
            .map(|m| m.marks.clone())
            .unwrap_or_default();
        let cfg = self.inner.config.read();
        recent(&marks, &current)
            .into_iter()
            .filter(|(c, _)| cfg.connectors.iter().any(|k| k.id == *c))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(c: &str, m: &str) -> Pick {
        Pick {
            connector: c.into(),
            model: m.into(),
            effort: None,
            speed: None,
        }
    }

    fn mark(at: u64, from: (&str, &str), to: (&str, &str)) -> Mark {
        Mark {
            at,
            from: (from.0.into(), from.1.into()),
            to: (to.0.into(), to.1.into()),
            why: String::new(),
        }
    }

    fn key(c: &str, m: &str) -> ModelKey {
        (c.into(), m.into())
    }

    #[test]
    fn the_latest_models_come_first_each_once() {
        let marks = [
            mark(2, ("api", "opus"), ("api", "haiku")),
            mark(5, ("api", "haiku"), ("acct", "sonnet")),
            mark(9, ("acct", "sonnet"), ("api", "opus")),
        ];
        assert_eq!(
            recent(&marks, &pick("api", "opus")),
            [
                key("api", "opus"),
                key("acct", "sonnet"),
                key("api", "haiku")
            ]
        );
        assert_eq!(recent(&[], &pick("api", "opus")), [key("api", "opus")]);
    }

    #[test]
    fn going_round_holds_its_list_and_goes_both_ways() {
        let list = || vec![key("a", "1"), key("a", "2"), key("b", "3")];
        let mut cycle = Cycle::default();
        let mut at = pick("a", "1");
        let go = |cycle: &mut Cycle, at: &mut Pick, back: bool| {
            let (c, m) = cycle.step("x", at, list, back).unwrap();
            *at = pick(&c, &m);
            at.model.clone()
        };
        assert_eq!(go(&mut cycle, &mut at, false), "2");
        assert_eq!(go(&mut cycle, &mut at, false), "3", "on, not back to 1");
        assert_eq!(go(&mut cycle, &mut at, false), "1", "round");
        assert_eq!(go(&mut cycle, &mut at, true), "3", "the other way");
        // A model picked elsewhere starts a list afresh.
        at = pick("a", "2");
        assert_eq!(go(&mut cycle, &mut at, false), "3");
        // Another conversation too.
        let other = cycle.step("y", &pick("b", "3"), || vec![key("b", "3")], false);
        assert_eq!(other, None, "nothing else to go to");
        // A model whose connector is gone: the first press goes to the latest other one.
        let gone = cycle.step(
            "z",
            &pick("old", "9"),
            || vec![key("a", "1"), key("a", "2")],
            false,
        );
        assert_eq!(gone, Some(key("a", "1")));
    }
}
