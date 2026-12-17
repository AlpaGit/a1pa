//! What calls the user in a conversation: the one rule of the list's warning disc, of a pane's
//! tab and of the taskbar's badge (`crate::badge`), so the badge's figure is the number of discs
//! in the list. Each thing that waits counts once: an approval or a question its agent waits on,
//! a goal blocked on the user's answer, a failure only the user repairs or a reply cut, a turn
//! out of usage (it waits for a limit's reset with nowhere else to run), and, for a row of the
//! list, what calls the user in its track, risen to it. A failure that repairs itself (a
//! breakdown, a limit once its wait is over) calls nobody, nor a question its agent went on
//! without: its notification told it once.

use std::collections::HashSet;

use alpaa_engine::conversations::Meta;
use alpaa_engine::subchats::track::Tracks;

use crate::family::{Family, FamilyRef};
use crate::model::{Model, Thread};

/// How many things wait for the user in family `f`: in each of its branches' threads, questions
/// and goal, whichever branch its row opens; one more when something calls the user in its track
/// (`risen` says it of a branch, by the set `risen` made).
pub(crate) fn of_family(model: &Model, f: &Family, risen: impl Fn(&str) -> bool) -> usize {
    of_members(model, &f.members, &f.latest, risen)
}

/// Same count as `of_family` over a borrowed `FamilyRef`, so badge tallies never clone `Meta`.
pub(crate) fn of_family_ref(
    model: &Model,
    f: &FamilyRef<'_>,
    risen: impl Fn(&str) -> bool,
) -> usize {
    of_members(model, f.members.as_slice(), f.latest, risen)
}

fn of_members<S: AsRef<str>>(
    model: &Model,
    members: &[S],
    latest: &Meta,
    risen: impl Fn(&str) -> bool,
) -> usize {
    let threads: usize = members
        .iter()
        .map(|m| of_thread(model.threads.get(m.as_ref())))
        .sum();
    let metas: usize = match members.len() {
        1 => of_meta(latest),
        _ => members
            .iter()
            .filter_map(|m| model.meta(m.as_ref()))
            .map(of_meta)
            .sum(),
    };
    let below = members.iter().any(|m| risen(m.as_ref()));
    threads + metas + usize::from(below)
}

/// How many things wait for the user in conversation `m` alone (a pane's tab, a child in a
/// track).
pub(crate) fn of_conversation(model: &Model, m: &Meta) -> usize {
    of_thread(model.threads.get(&m.id)) + of_meta(m)
}

/// The conversations of the list under which something calls the user in a track, at any
/// depth: borrowed ids, reusing an already-built `tracks`.
pub(crate) fn risen_with_tracks<'a>(model: &'a Model, tracks: &Tracks<'a>) -> HashSet<&'a str> {
    tracks.risen(&model.list, |m| of_conversation(model, m) > 0)
}

/// What its thread shows: each approval of its CLI open, a turn out of usage, a failure that
/// calls the user back.
fn of_thread(t: Option<&Thread>) -> usize {
    t.map_or(0, |t| {
        let usage = alpaa_engine::notify::turn_calls_user(t.turn.as_ref());
        let failure = t
            .failure
            .as_ref()
            .is_some_and(|f| alpaa_engine::notify::failure_calls_user(f.kind));
        t.asks.waiting() + usize::from(usage) + usize::from(failure)
    })
}

/// What its meta says: each question its agent waits on, a goal blocked on the user's answer.
fn of_meta(m: &Meta) -> usize {
    let questions = m
        .questions
        .iter()
        .flat_map(|s| &s.questions)
        .filter(|q| q.answer.is_none() && q.question.blocks)
        .count();
    questions + usize::from(alpaa_engine::goal::waits_for_user(m.goal.as_ref()))
}

#[cfg(test)]
mod tests {
    use alpaa_engine::{Failure, FailureKind};

    use super::*;

    /// A failure only the user repairs, a reply cut, or a turn out of usage calls the user back;
    /// a failure that repairs itself (a breakdown, a limit whose wait is over) leaves the row and
    /// the button bare, as a quiet thread does.
    #[test]
    fn only_a_failure_the_user_repairs_calls() {
        let failed = |kind| {
            let mut t = Thread::default();
            t.failure = Some(Failure {
                kind,
                text: String::new(),
                connector: None,
            });
            t
        };
        assert_eq!(of_thread(Some(&failed(FailureKind::Auth))), 1);
        assert_eq!(of_thread(Some(&failed(FailureKind::Cut))), 1);
        assert_eq!(of_thread(Some(&failed(FailureKind::Limit))), 0);
        let mut held = failed(FailureKind::Limit);
        held.turn = Some(alpaa_engine::TurnState::Waiting {
            why: String::new(),
            until: None,
            limit: true,
            in_call: false,
        });
        assert_eq!(of_thread(Some(&held)), 1, "out of usage");
        assert_eq!(of_thread(Some(&failed(FailureKind::Down))), 0);
        assert_eq!(of_thread(Some(&Thread::default())), 0);
        assert_eq!(of_thread(None), 0);
    }

    /// Each question its agent waits on counts; one it went on without does not, settled out of
    /// sight or not.
    #[test]
    fn each_question_that_blocks_counts() {
        use alpaa_engine::questions::{Asked, Set};
        let asked = |blocks| Asked {
            question: alpaa_core::Question {
                head: String::new(),
                text: "Normal difficulty?".into(),
                context: String::new(),
                choices: Vec::new(),
                multi: false,
                blocks,
                secret: false,
                closed: false,
            },
            answer: None,
            was: None,
        };
        let mut m =
            alpaa_engine::conversations::fresh("c".into(), None, None, String::new(), Vec::new());
        m.settled = true;
        m.questions.push(Set {
            n: 1,
            cli: false,
            from_cli: false,
            questions: vec![asked(false), asked(true), asked(true)],
            next: None,
            from: None,
        });
        assert_eq!(of_meta(&m), 2);
        m.questions[0].questions.retain(|q| !q.question.blocks);
        assert_eq!(of_meta(&m), 0, "the agent went on");
    }
}
