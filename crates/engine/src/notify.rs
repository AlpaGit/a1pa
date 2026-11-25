//! The system's notifications (`Config::notifications`, off unless the user turns them on):
//! only for what waits on the user, while the window is not in front: a question or an approval
//! asked, a turn that failed in a way only the user can repair or was cut at its length limit,
//! a goal blocked on the user's answer, a conversation out of usage (its turn waits for a
//! limit's reset with nowhere else to run: it works again sooner only if the user gives it
//! another account or model). Never for work that just ended (a reply, a goal met), a step of a
//! turn, a sub-agent, nor a breakdown, retried on its own: the list's marks say those without a
//! call from the system (the user's choices, 2026-11-19). The rule is here, apart from how a
//! system shows it, for any interface that shows them.

use crate::{FailureKind, TurnState};

/// What happened, as the engine told it.
// Copy: a tag and a flag, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A turn at work ended.
    Ended,
    /// The agent asks the user: an approval, or a question, whether it waits on the answer or
    /// went on meanwhile.
    Asks,
    /// The conversation's goal is met (`met`), or blocked on the user's answer.
    Goal { met: bool },
    /// A turn began to wait for a usage limit's reset (`TurnState::out_of_usage`).
    OutOfUsage,
}

/// The conversation as it stands once the moment settled (a failure said right after its turn,
/// the queue taking over, an answer from another interface).
// Copy: a few facts, read by value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// A turn runs again (the queue's next message).
    pub running: bool,
    /// Its turn still waits for a usage limit's reset: nothing took it meanwhile.
    pub out_of_usage: bool,
    /// The failure it shows, if any.
    pub failure: Option<FailureKind>,
    /// An approval or a question still waits for the user's answer.
    pub asking: bool,
    /// Its goal is at work: a turn's end is a round, the goal's own moment says the rest.
    pub goal_on: bool,
}

/// The notification's words, under the conversation's title, if the moment waits on the user:
/// a question still open; a goal blocked on the user's answer; a turn still out of usage; a
/// turn that ended, nothing running after it, that failed in a way only the user repairs or was
/// cut at its length limit.
pub fn told(m: Moment, now: Now) -> Option<&'static str> {
    match m {
        Moment::Asks => now.asking.then(words::asks),
        // Moved to another connector or reset meanwhile: it works again, nobody is called.
        Moment::OutOfUsage => now.out_of_usage.then(words::out_of_usage),
        // A turn runs again (the user wrote, the goal went on): nothing waits on the user.
        Moment::Goal { .. } if now.running => None,
        // Done: nothing waits on the user.
        Moment::Goal { met: true } => None,
        Moment::Goal { met: false } => Some(crate::goal::said::goal_waits_you()),
        // The next turn runs, or a question says it better: its own moment comes.
        Moment::Ended if now.running || now.asking || now.goal_on => None,
        Moment::Ended => match now.failure {
            Some(kind) if waits_on_user(kind) => Some(words::failed()),
            Some(FailureKind::Cut) => Some(words::cut()),
            // Repaired or retried on its own, or simply done: nothing waits on the user.
            Some(_) | None => None,
        },
    }
}

/// Whether a failure shown calls the user back: one only the user repairs, or a reply cut at its
/// length limit; never one that repairs itself. The taskbar's count weighs failures by it.
pub fn failure_calls_user(kind: FailureKind) -> bool {
    waits_on_user(kind) || kind == FailureKind::Cut
}

/// Whether a conversation's turn, as it stands, calls the user back: out of usage, it can no
/// longer work, and only the user makes it work sooner than the reset (another account, another
/// model). The taskbar's count and the list's marks weigh turns by it. A failure of a limit shown
/// once the wait is over (the user stopped it) calls nobody: `failure_calls_user`.
pub fn turn_calls_user(turn: Option<&TurnState>) -> bool {
    turn.is_some_and(TurnState::out_of_usage)
}

/// A failure only the user can repair: a connector to reconnect or pay, a program to install,
/// a model that refused, none that can run the conversation.
fn waits_on_user(kind: FailureKind) -> bool {
    // Every kind named: one added later is weighed here, never left out in silence.
    match kind {
        FailureKind::Auth
        | FailureKind::Credit
        | FailureKind::Refused
        | FailureKind::NoConnector
        | FailureKind::Missing => true,
        // A breakdown, an unknown error are tried again; a limit calls the user by its turn while
        // it waits (`turn_calls_user`), not by its failure once that wait is over; a disk
        // refusal keeps what it could not write and writes it again; an unreadable conversation
        // opens again when shown; a cut has its own words.
        FailureKind::Limit
        | FailureKind::Down
        | FailureKind::Unknown
        | FailureKind::Disk
        | FailureKind::Unreadable
        | FailureKind::Cut => false,
    }
}

/// The words, in French and in English (AGENTS.md §9).
pub mod words {
    crate::texts! {
        failed { fr: "Échec : ouvre la conversation pour voir pourquoi", en: "Failed: open the conversation to see why" }
        cut { fr: "Réponse coupée à sa longueur maximale", en: "Reply cut at its length limit" }
        asks { fr: "L'agent attend ta réponse", en: "The agent is waiting for your answer" }
        out_of_usage { fr: "Limite d'usage atteinte : la conversation est à l'arrêt", en: "Usage limit reached: the conversation is on hold" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure the user repairs, a cut, an open question, a blocked goal and a turn out of
    /// usage call the user back; a finished reply or goal, what repairs itself, a turn the queue
    /// goes on with, a question answered or a limit lifted meanwhile do not.
    #[test]
    fn only_what_waits_on_the_user_is_worth_a_notification() {
        let failed = |kind| Now {
            failure: Some(kind),
            ..Now::default()
        };
        let idle = Now::default();
        assert_eq!(told(Moment::Ended, idle), None, "a finished reply");
        assert_eq!(
            told(Moment::Ended, failed(FailureKind::Auth)),
            Some(words::failed())
        );
        let running = Now {
            running: true,
            ..failed(FailureKind::Auth)
        };
        assert_eq!(told(Moment::Ended, running), None, "the queue goes on");
        assert_eq!(told(Moment::Ended, failed(FailureKind::Limit)), None);
        assert_eq!(told(Moment::Ended, failed(FailureKind::Down)), None);
        assert_eq!(
            told(Moment::Ended, failed(FailureKind::Cut)),
            Some(words::cut())
        );
        let asking = Now {
            asking: true,
            ..idle
        };
        assert_eq!(told(Moment::Asks, asking), Some(words::asks()));
        assert_eq!(told(Moment::Asks, idle), None, "answered meanwhile");
        let held = Now {
            running: true,
            out_of_usage: true,
            ..failed(FailureKind::Limit)
        };
        assert_eq!(told(Moment::OutOfUsage, held), Some(words::out_of_usage()));
        assert_eq!(told(Moment::OutOfUsage, running), None, "moved meanwhile");
        let wait = TurnState::Waiting {
            why: String::new(),
            until: None,
            limit: true,
            in_call: false,
            folder: None,
        };
        assert!(turn_calls_user(Some(&wait)));
        assert!(!turn_calls_user(Some(&TurnState::Running)));
        let met = Moment::Goal { met: true };
        let blocked = Moment::Goal { met: false };
        assert_eq!(told(met, idle), None, "a goal met");
        assert_eq!(
            told(blocked, idle),
            Some(crate::goal::said::goal_waits_you())
        );
        let next = Now {
            running: true,
            ..idle
        };
        assert_eq!(told(blocked, next), None, "the next turn runs");
        let rounds = Now {
            goal_on: true,
            ..failed(FailureKind::Auth)
        };
        assert_eq!(told(Moment::Ended, rounds), None, "a round of a goal");
        for (name, fr, en) in words::ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
        }
    }
}
