//! Sending to several models at once: in the model list, Shift and a click (or Shift+Enter on
//! the highlighted line) add a model the next message goes to as well, or take it away; a plain
//! click comes back to one model. The conversation answers on its own model, and each other one
//! answers anew on a branch cut right after the message, its versions on the reply
//! (`alpaa_engine::fan`); in a conversation that works in folders, they read and propose, the
//! conversation's own model alone changes the files. The choice holds for the next message of the
//! conversation it was made in, and goes with it.

use alpaa_core::Pick;
use alpaa_engine::connect::Offering;
use gpui::{App, Context};

use super::Composer;
use super::pick_list::label_on;
use crate::strings as s;

/// The other models the next message goes to, and the conversation they were picked in (None:
/// a new one).
#[derive(Default)]
pub(super) struct Also {
    of: Option<String>,
    picks: Vec<Pick>,
}

impl Composer {
    /// Whether `a` and `b` name the same model of one connector (one of its names for it too).
    fn same_model(&self, a: &Pick, b: &Pick, cx: &App) -> bool {
        a.connector == b.connector
            && (a.model == b.model
                || self
                    .model
                    .read(cx)
                    .connectors
                    .iter()
                    .find(|c| c.config.id == a.connector)
                    .is_some_and(|c| Offering::of(c).same(&a.model, &b.model)))
    }

    /// The other models the next message of the conversation shown goes to: those added, less
    /// the conversation's own (picked since by a key, a recent model, a template).
    pub(super) fn also_picks(&self, cx: &App) -> Vec<Pick> {
        if self.also.of != self.draft_of || self.also.picks.is_empty() {
            return Vec::new();
        }
        let own = self.current_pick(cx);
        // Copied: a few picks, while some are added.
        self.also
            .picks
            .iter()
            .filter(|p| !own.as_ref().is_some_and(|o| self.same_model(o, p, cx)))
            .cloned()
            .collect()
    }

    /// Whether the next message goes to model `pick` too.
    pub(super) fn also_has(&self, pick: &Pick, cx: &App) -> bool {
        self.also.of == self.draft_of
            && self.also.picks.iter().any(|p| self.same_model(p, pick, cx))
    }

    /// Adds model `pick` to those the next message goes to as well, or takes it away. The
    /// conversation's own model is always one of them.
    pub(super) fn toggle_also(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let own = self.current_pick(cx);
        if own.as_ref().is_some_and(|o| self.same_model(o, &pick, cx)) {
            return;
        }
        if self.also.of != self.draft_of {
            // Copied: the choice remembers the conversation it was made in.
            self.also.of = self.draft_of.clone();
            self.also.picks.clear();
        }
        let at = self
            .also
            .picks
            .iter()
            .position(|p| self.same_model(p, &pick, cx));
        match at {
            Some(k) => {
                self.also.picks.remove(k);
            }
            None => {
                // One of its models chosen: a key refused its list is read again.
                self.model.read(cx).engine.models_touched(&pick.connector);
                let pick = self.carried(pick, cx);
                self.also.picks.push(pick);
            }
        }
        cx.notify();
    }

    /// Back to one model: a plain pick.
    pub(super) fn clear_also(&mut self) {
        self.also.picks.clear();
    }

    /// The other models, taken for the message that goes now.
    pub(super) fn take_also(&mut self, cx: &App) -> Vec<Pick> {
        let picks = self.also_picks(cx);
        self.also.picks.clear();
        picks
    }

    /// The line under the composer while the next message goes to other models too: their
    /// names, and in a conversation that works in folders, that they change no file.
    pub(super) fn also_status(&self, cx: &App) -> Option<String> {
        let picks = self.also_picks(cx);
        if picks.is_empty() {
            return None;
        }
        let model = self.model.read(cx);
        // Owned: each name is made from its connector's offering (a few at most).
        let names: Vec<String> = picks
            .iter()
            .map(
                |p| match model.connectors.iter().find(|c| c.config.id == p.connector) {
                    Some(c) => label_on(c, &p.model),
                    None => crate::connect::model_label(&p.model),
                },
            )
            .collect();
        let folders = self
            .draft_of
            .as_deref()
            .and_then(|id| model.meta(id))
            .is_some_and(|m| !m.folders.is_empty());
        let words = match (names.len() == 1, folders) {
            (true, false) => s::also_to_one(),
            (false, false) => s::also_to(),
            (true, true) => s::also_to_one_reading(),
            (false, true) => s::also_to_reading(),
        };
        // Allocated: the line's words, while other models are added.
        Some(words.replace("{models}", &joined(&names)))
    }

    /// `pick` with the effort and the speed in force now, where its model takes them: a model
    /// added keeps what the user set, as one picked does.
    pub(super) fn carried(&self, mut pick: Pick, cx: &App) -> Pick {
        let was = self.current_pick(cx);
        let model = self.model.read(cx);
        let offering = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)
            .map(Offering::of);
        let takes_effort = |e: &String| offering.is_some_and(|o| o.takes_effort(&pick.model, e));
        let takes_speed = |sp: &String| offering.is_some_and(|o| o.takes_speed(&pick.model, sp));
        // Cloned: the new pick keeps the effort it carries over (one short word).
        pick.effort = was
            .as_ref()
            .and_then(|p| p.effort.clone())
            .filter(takes_effort);
        pick.speed = was.and_then(|p| p.speed).filter(takes_speed);
        pick
    }
}

/// Names joined as a sentence says them: "a", "a et b", "a, b et c". Allocated: the words of the
/// line, made while other models are added.
fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        // Copied: the one name is the whole line.
        [one] => one.clone(),
        [rest @ .., last] => s::also_and()
            .replace("{a}", &rest.join(", "))
            .replace("{b}", last),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_join_as_a_sentence_says_them() {
        let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::Fr);
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(joined(&n(&["Sonnet"])), "Sonnet");
        assert_eq!(joined(&n(&["Sonnet", "GPT"])), "Sonnet et GPT");
        assert_eq!(
            joined(&n(&["Sonnet", "GPT", "Grok"])),
            "Sonnet, GPT et Grok"
        );
    }
}
