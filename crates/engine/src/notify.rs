//! The system's notifications (`Config::notifications`, off unless the user turns them on):
//! while the window is not in front, a turn at work that ran long ended, a turn failed in a way
//! only the user can repair, the coding agent asks the user, or the conversation's goal is met
//! or blocked on the user's answer. Never for a step of a turn, a
//! sub-agent, a short reply, nor what repairs itself (a limit, a breakdown, retried on their
//! own): what a glance at the list says needs no call from the system. The rule is here, apart
//! from how a system shows it, for any interface that shows them (the window does today).

use crate::FailureKind;

/// A turn that ran at least this long, in milliseconds, is worth a call back when it ends.
pub const LONG_MS: i64 = 10_000;

/// What happened, as the engine told it.
// Copy: a tag and a duration, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A turn at work ended after running `ran_ms`.
    Ended { ran_ms: i64 },
    /// The coding agent asks the user (an approval).
    Asks,
    /// The conversation's goal is met (`met`), or blocked on the user's answer.
    Goal { met: bool },
}

/// The conversation as it stands once the moment settled (a failure said right after its turn,
/// the queue taking over, an answer from another interface).
// Copy: three facts, read by value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// A turn runs again (the queue's next message).
    pub running: bool,
    /// The failure it shows, if any.
    pub failure: Option<FailureKind>,
    /// An approval still waits for the user's answer.
    pub asking: bool,
    /// Its goal is at work: a turn's end is a round, the goal's own moment says the rest.
    pub goal_on: bool,
}

/// The notification's words, under the conversation's title, if the moment is worth one: a
/// question still open; a turn that ended, nothing running after it, that failed in a way only
/// the user repairs, was cut at its length limit, or ran long.
pub fn told(m: Moment, now: Now) -> Option<&'static str> {
    match m {
        Moment::Asks => now.asking.then(words::asks),
        // A turn runs again (the user wrote, the goal went on): nothing waits on the user.
        Moment::Goal { .. } if now.running => None,
        Moment::Goal { met: true } => Some(crate::goal::said::goal_report_met_plain()),
        Moment::Goal { met: false } => Some(crate::goal::said::goal_waits_you()),
        // The next turn runs, or a question says it better: its own moment comes.
        Moment::Ended { .. } if now.running || now.asking || now.goal_on => None,
        Moment::Ended { ran_ms } => match now.failure {
            Some(kind) if waits_on_user(kind) => Some(words::failed()),
            Some(FailureKind::Cut) => Some(words::cut()),
            // Repaired or retried on its own: nothing to call the user for.
            Some(_) => None,
            None => (ran_ms >= LONG_MS).then(words::finished),
        },
    }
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
        // A limit, a breakdown, an unknown error are tried again; a disk refusal keeps what it
        // could not write and writes it again; an unreadable conversation opens again when
        // shown; a cut has its own words.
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
        finished { fr: "Réponse terminée", en: "Reply finished" }
        failed { fr: "Échec : ouvre la conversation pour voir pourquoi", en: "Failed: open the conversation to see why" }
        cut { fr: "Réponse coupée à sa longueur maximale", en: "Reply cut at its length limit" }
        asks { fr: "L'agent attend ta réponse", en: "The agent is waiting for your answer" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long turn, a failure the user repairs, a cut and an open question call the user back; a
    /// short reply, what repairs itself, a turn the queue goes on with and a question answered
    /// meanwhile do not.
    #[test]
    fn only_what_waits_on_the_user_is_worth_a_notification() {
        let ended = |ran_ms| Moment::Ended { ran_ms };
        let failed = |kind| Now {
            failure: Some(kind),
            ..Now::default()
        };
        let idle = Now::default();
        assert_eq!(told(ended(3_000), idle), None, "a short reply");
        assert_eq!(told(ended(LONG_MS), idle), Some(words::finished()));
        let running = Now {
            running: true,
            ..idle
        };
        assert_eq!(told(ended(LONG_MS), running), None, "the queue goes on");
        assert_eq!(
            told(ended(500), failed(FailureKind::Auth)),
            Some(words::failed())
        );
        assert_eq!(told(ended(LONG_MS), failed(FailureKind::Limit)), None);
        assert_eq!(told(ended(LONG_MS), failed(FailureKind::Down)), None);
        assert_eq!(
            told(ended(500), failed(FailureKind::Cut)),
            Some(words::cut())
        );
        let asking = Now {
            asking: true,
            ..idle
        };
        assert_eq!(told(Moment::Asks, asking), Some(words::asks()));
        assert_eq!(told(Moment::Asks, idle), None, "answered meanwhile");
        assert_eq!(told(ended(LONG_MS), asking), None, "the question says it");
        let met = Moment::Goal { met: true };
        let blocked = Moment::Goal { met: false };
        assert_eq!(
            told(met, idle),
            Some(crate::goal::said::goal_report_met_plain())
        );
        assert_eq!(
            told(blocked, idle),
            Some(crate::goal::said::goal_waits_you())
        );
        assert_eq!(told(met, running), None, "the next turn runs");
        let rounds = Now {
            goal_on: true,
            ..idle
        };
        assert_eq!(told(ended(LONG_MS), rounds), None, "a round of a goal");
        for (name, fr, en) in words::ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
        }
    }
}
