//! Where a conversation changed model or account, kept with it (`Meta::marks`): the user's own
//! changes and the automatic switch's, each said in a quiet line of the thread where it happened
//! (before the message sent on the new pick, or before the reply the switch moved).
//!
//! A mark costs a few dozen bytes in the conversation's `meta.json`, only where a change
//! happened: a conversation that never changed has none. Several picks before the next message
//! make one mark, and none if they come back to where they started. Effort and speed are not
//! marked: the line says which model and account answered.

use alpaa_core::Pick;
use serde::{Deserialize, Serialize};

use crate::Inner;
use crate::conversations::Meta;
use crate::lang::{self, Lang};

/// A change of model or account before message `at` (the number of messages logged then):
/// connector and model before and after; `why` is empty when the user chose it, else the
/// automatic switch's reason (`chat::switch`). Written as `[at, from connector, from model, to
/// connector, to model, why]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Wire", into = "Wire")]
pub struct Mark {
    pub at: u64,
    pub from: (String, String),
    pub to: (String, String),
    pub why: String,
}

type Wire = (u64, String, String, String, String, String);

impl From<Wire> for Mark {
    fn from((at, fc, fm, tc, tm, why): Wire) -> Mark {
        Mark {
            at,
            from: (fc, fm),
            to: (tc, tm),
            why,
        }
    }
}

impl From<Mark> for Wire {
    fn from(m: Mark) -> Wire {
        (m.at, m.from.0, m.from.1, m.to.0, m.to.1, m.why)
    }
}

/// The `why` of a change the user made while messages waited for an answer (a refusal, a usage
/// limit): those are asked again at once on the new pick, so it goes before that reply.
pub const ASKED_AGAIN: &str = "asked again";

impl Mark {
    /// The user changed it (else the automatic switch did).
    pub fn by_user(&self) -> bool {
        self.why.is_empty() || self.why == ASKED_AGAIN
    }

    /// The user's change asked waiting messages again: it goes before the reply, not before the
    /// next message.
    pub fn asks_again(&self) -> bool {
        self.why == ASKED_AGAIN
    }
}

fn key(p: &Pick) -> (String, String) {
    (p.connector.clone(), p.model.clone())
}

/// `marks` after a change from `from` to `to` with `count` messages logged; whether they
/// changed. Nothing before the first message (there is nothing to tell apart), nor for a change
/// of effort or speed. The user's change joins theirs made since the last message logged, and
/// that mark goes if it comes back to where it started.
pub(crate) fn add(marks: &mut Vec<Mark>, count: u64, from: &Pick, to: &Pick, why: &str) -> bool {
    let (from, to) = (key(from), key(to));
    if count == 0 || from == to {
        return false;
    }
    if (why.is_empty() || why == ASKED_AGAIN)
        && let Some(last) = marks.last_mut()
        && last.by_user()
        && last.at == count
    {
        last.to = to;
        last.why = why.to_string();
        if last.from == last.to {
            marks.pop();
        }
        return true;
    }
    marks.push(Mark {
        at: count,
        from,
        to,
        why: why.to_string(),
    });
    true
}

impl Inner {
    /// The `why` of the user's own change on `id`: empty, or `ASKED_AGAIN` when messages wait for
    /// an answer and no turn runs (the new pick asks them again at once).
    pub(crate) fn user_pick_why(&self, id: &str) -> &'static str {
        let waits = self.chats.lock().get(id).is_some_and(|c| {
            let st = c.st.lock();
            !st.busy && (!st.wait.is_empty() || !st.refused.is_empty())
        });
        if waits { ASKED_AGAIN } else { "" }
    }

    /// Keeps where conversation `id` changed pick, when its memory is open here (its count says
    /// where): the front end showing it opened it, and so did a turn the switch moves.
    pub(crate) fn mark_pick(&self, id: &str, from: &Pick, to: &Pick, why: &str) {
        let Some(count) = self.chats.lock().get(id).map(|c| c.mem.count()) else {
            return;
        };
        let mut convs = self.convs.lock();
        let Some(mut marks) = convs.get(id).map(|m| m.marks.clone()) else {
            return;
        };
        if add(&mut marks, count, from, to, why) {
            convs.update(id, |m| m.marks = marks);
        }
    }

    /// A branch cut before message `at` (its meta just made): the changes it shares with its
    /// parent (`marks`) are its own too.
    pub(crate) fn inherit_marks(&self, branch: Meta, marks: &[Mark], at: u64) -> Meta {
        let marks: Vec<Mark> = marks.iter().filter(|m| m.at < at).cloned().collect();
        if marks.is_empty() {
            return branch;
        }
        let id = branch.id.clone();
        let updated = self.convs.lock().update(&id, |m| m.marks = marks);
        updated.unwrap_or(branch)
    }

    /// A branch cut before message `at` and answered by another model than its parent's (a
    /// message sent to several models): the change, the user's, is marked where it starts,
    /// before the reply when the branch answers anew (`answers`), else before its message.
    pub(crate) fn mark_branch(
        &self,
        branch: Meta,
        at: u64,
        from: &Pick,
        to: &Pick,
        answers: bool,
    ) -> Meta {
        // Cloned: the branch's marks grow by one (a few, inherited just before).
        let mut marks = branch.marks.clone();
        let why = if answers { ASKED_AGAIN } else { "" };
        if !add(&mut marks, at, from, to, why) {
            return branch;
        }
        // Owned: the update names the branch, which it gives back.
        let id = branch.id.clone();
        let updated = self.convs.lock().update(&id, |m| m.marks = marks);
        updated.unwrap_or(branch)
    }
}

/// Why a switch moved a conversation (`Mark::why`, as the engine says it), in the interface's
/// language: the same words in every front end. A window over its line says itself
/// (`over:week:93`, `over:short:91`: the week, the five hours, and how full it is).
pub fn switch_why(why: &str) -> std::borrow::Cow<'static, str> {
    if let Some(rest) = why.strip_prefix("over:")
        && let Some((which, pct)) = rest.split_once(':')
        && let Some((pct, line)) = pct
            .split_once(':')
            .map_or(Some((pct, None)), |(p, l)| Some((p, l.parse::<u32>().ok())))
        && let Ok(pct) = pct.parse::<u32>()
    {
        let text = match (lang::current(), which) {
            (Lang::Fr, "short") => "{n} % des 5 heures utilisés",
            (Lang::Fr, "model") => "{n} % de la limite du modèle utilisés",
            (Lang::Fr, _) => "{n} % de la semaine utilisés",
            (Lang::En, "short") => "{n}% of the five hours used",
            (Lang::En, "model") => "{n}% of the model's limit used",
            (Lang::En, _) => "{n}% of the week used",
        };
        // Allocated: the words with the share in them, and the line it passed when the engine
        // said it, once per line drawn.
        let said = text.replace("{n}", &pct.to_string());
        return match line {
            Some(l) => match lang::current() {
                Lang::Fr => format!("{said}, seuil {l} %"),
                Lang::En => format!("{said}, threshold {l}%"),
            }
            .into(),
            None => said.into(),
        };
    }
    std::borrow::Cow::Borrowed(match (lang::current(), why) {
        (Lang::Fr, "over:spend") => "dépense du jour atteinte",
        (Lang::En, "over:spend") => "day's spending reached",
        (Lang::Fr, "resets sooner") => "pour finir d'abord la semaine qui se termine le plus tôt",
        (Lang::En, "resets sooner") => "to use first the week that ends soonest",
        (Lang::Fr, "an account has room again") => "un compte a de nouveau de la marge",
        (Lang::En, "an account has room again") => "an account has room again",
        (Lang::Fr, "signed out") => "déconnecté",
        (Lang::Fr, "at its usage limit") => "limite d'usage atteinte",
        (Lang::Fr, "out of credit") => "crédit épuisé",
        (Lang::Fr, "usage threshold reached") => "seuil d'usage atteint",
        (Lang::Fr, "back to the preferred account") => "retour au compte préféré",
        (Lang::Fr, "back to the project's account") => "retour au compte du projet",
        (Lang::Fr, "the project's account") => "c'est le compte du projet",
        (Lang::Fr, "model redirect") => "redirection de modèle",
        (Lang::Fr, _) => "indisponible",
        (Lang::En, "signed out") => "signed out",
        (Lang::En, "at its usage limit") => "usage limit reached",
        (Lang::En, "out of credit") => "out of credit",
        (Lang::En, "usage threshold reached") => "usage threshold reached",
        (Lang::En, "back to the preferred account") => "back to the preferred account",
        (Lang::En, "back to the project's account") => "back to the project's account",
        (Lang::En, "the project's account") => "it is the project's account",
        (Lang::En, "model redirect") => "model redirect",
        (Lang::En, _) => "unavailable",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A switch over a line names the window, how full it is and the line it passed; another reason
    /// keeps its words.
    #[test]
    fn a_switch_over_a_line_says_which_window() {
        assert!(switch_why("over:week:93").contains("93"));
        assert!(switch_why("over:short:91").contains("91"));
        // The line it passed, when the engine said it (the user's threshold).
        let said = switch_why("over:short:91:85");
        assert!(said.contains("91") && said.contains("85"), "{said}");
        assert!(!switch_why("signed out").is_empty());
    }

    fn pick(connector: &str, model: &str) -> Pick {
        Pick {
            connector: connector.into(),
            model: model.into(),
            effort: None,
            speed: None,
        }
    }

    /// Several picks before the next message say one change; coming back says none; a change
    /// of effort is no change; nothing is marked before the first message.
    #[test]
    fn picks_before_a_message_make_one_mark() {
        let (a, b, c) = (pick("x", "a"), pick("x", "b"), pick("y", "c"));
        let mut marks = Vec::new();
        assert!(!add(&mut marks, 0, &a, &b, ""), "nothing said yet");
        assert!(add(&mut marks, 4, &a, &b, ""));
        assert!(add(&mut marks, 4, &b, &c, ""));
        assert_eq!(
            marks,
            vec![Mark {
                at: 4,
                from: ("x".into(), "a".into()),
                to: ("y".into(), "c".into()),
                why: String::new(),
            }]
        );
        assert!(add(&mut marks, 4, &c, &a, ""));
        assert!(marks.is_empty(), "back where it started");
        let high = Pick {
            effort: Some("high".into()),
            ..a.clone()
        };
        assert!(!add(&mut marks, 4, &a, &high, ""));
        assert!(marks.is_empty());
    }

    /// A change after a message is a mark of its own; the switch's never joins the user's.
    #[test]
    fn changes_apart_keep_their_marks() {
        let (a, b) = (pick("x", "a"), pick("y", "b"));
        let mut marks = Vec::new();
        add(&mut marks, 2, &a, &b, "");
        add(&mut marks, 2, &b, &a, "usage threshold reached");
        add(&mut marks, 6, &a, &b, "");
        assert_eq!(marks.len(), 3);
        assert!(marks[0].by_user() && !marks[1].by_user() && marks[2].by_user());
        assert_eq!(marks[1].at, 2);
    }

    /// A mark is written as one short array, and reads back the same.
    #[test]
    fn a_mark_is_a_few_bytes() {
        let m = Mark {
            at: 12,
            from: ("c1".into(), "claude-opus-4-1".into()),
            to: ("c2".into(), "gpt-5".into()),
            why: String::new(),
        };
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(json, r#"[12,"c1","claude-opus-4-1","c2","gpt-5",""]"#);
        assert_eq!(serde_json::from_str::<Mark>(&json).unwrap(), m);
    }
}
