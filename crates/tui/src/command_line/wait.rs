//! A command that waits on a conversation (`wait`, and `run` or `send` unless told not to): it
//! waits until the conversation rests, as the engine says it (`Reply::rest`: not the first end of
//! a turn, but once nothing it holds leads to another), then says the reply of its last turn, or
//! the failure only the user repairs that ended it. A host that leaves meanwhile is waited for;
//! for a person, one is started again when none comes, as when the command began.

use std::time::{Duration, Instant};

use alpaa_engine::command_line::said;
use alpaa_engine::host::{Front, LinkState};
use alpaa_engine::{Failure, FailureKind, TurnState};
use serde_json::json;

use super::watch::{Watch, linked};
use super::{HOST_LINK, out, say};
use crate::texts;

/// How often a wait looks again when nothing was heard: a report delivered without a turn
/// (a review with no finding) changes no turn's state. Right after the conversation's turn ended,
/// sooner: what follows it (`Settling`) takes milliseconds and tells nothing when it is done.
const LOOK: Duration = Duration::from_secs(2);
const SOON: Duration = Duration::from_millis(250);
/// How many looks come soon after the turn ended, before the wait looks every `LOOK` again (its
/// children, its reviewer, its goal's reviewer keep it from resting, sometimes for hours).
const SOON_LOOKS: u32 = 8;
/// How many reads in a row may go unanswered by a host that is linked before the wait gives up.
const UNANSWERED: u32 = 2;
/// How long a person's wait goes without a host before it starts one again.
const ALONE: Duration = Duration::from_secs(3);

/// Where the reply a wait says starts from, and what the command did.
pub(super) struct Since {
    /// The count before its message: the reply of the last turn from there.
    pub after: u64,
    /// A failure shown when the command linked is the conversation's last word when it rests
    /// from the start (`wait` on a conversation at rest).
    pub shown: bool,
    /// The command sent a message: one that never reached the journal (a stop gave it back to
    /// the draft) is said so.
    pub sent: bool,
    /// A person's message, which opens a turn of its own (an agent's may join the turn at work,
    /// between its tool calls): when the last turn began before it, it never went.
    pub opens: bool,
    /// A person's command: it may start a host when none is left (never from an agent's shell).
    pub may_host: bool,
}

/// Waits until conversation `id` rests, then says its last turn's reply (or the failure that
/// ended it): what the process returns.
pub(super) fn finish(front: &Front, watch: &Watch, id: &str, from: Since, json: bool) -> i32 {
    let (mut said_waiting, mut said_user, mut unanswered) = (false, false, 0);
    let mut first = true;
    let mut rested_at_once = false;
    // The last read said a turn waits for the user, and how many soon looks are left.
    let (mut waits_user, mut soon) = (false, SOON_LOOKS);
    let read = loop {
        // The user quit a1pa: no host of its own is started again behind their back.
        if front.host_quit_by_user() {
            tell!("{}", said::quit_by_user());
            return 1;
        }
        // A host that left while a turn waited for the user is not started again: it would ask
        // anew, then leave again, while nobody answers here.
        if !host_found(front, watch, from.may_host && !waits_user) {
            match (front.host_quit_by_user(), waits_user) {
                (true, _) => tell!("{}", said::quit_by_user()),
                (false, true) => tell!("{}", said::open_to_answer()),
                (false, false) => tell!("{}", said::not_reached()),
            }
            return 1;
        }
        let changes = watch.heard().changes;
        // Owned: the id travels to the host with each read.
        let read = match front.cli_reply_read(id.to_string(), Some(from.after)) {
            Some(read) => read,
            // Its host left meanwhile: another one is waited for.
            None if !front.reached() => continue,
            None => {
                unanswered += 1;
                if unanswered >= UNANSWERED {
                    tell!("{}", said::no_answer());
                    return 1;
                }
                continue;
            }
        };
        unanswered = 0;
        let Some(read) = read else {
            tell!("{}", said::no_conversation().replace("{arg}", id));
            return 1;
        };
        if first {
            rested_at_once = read.rest;
            first = false;
        }
        if read.rest {
            break read;
        }
        waits_user = read.asks;
        if read.asks && !said_user {
            said_user = true;
            tell!("{}", said::waits_user());
        }
        if read.waiting && !said_waiting {
            said_waiting = true;
            tell!("{}", said::waiting());
        }
        // Its own turn over, what follows it settles in a moment: looked at again soon, a few
        // times; then as when nothing is heard.
        let ended = watch
            .heard()
            .turns
            .get(id)
            .is_none_or(|t| *t == TurnState::Idle);
        let look = match ended && soon > 0 {
            true => {
                soon -= 1;
                SOON
            }
            false => {
                if !ended {
                    soon = SOON_LOOKS;
                }
                LOOK
            }
        };
        watch.until(look, |h| h.changes != changes);
    };
    let failure = {
        let mut h = watch.heard();
        let new = h.failures.remove(id).filter(|f| needs_user(f.kind));
        let shown = (from.shown && rested_at_once)
            .then(|| h.shown.remove(id))
            .flatten()
            .filter(|f| needs_user(f.kind));
        new.or(shown)
    };
    let never_went = read.count <= from.after || (from.opens && !read.opened);
    if from.sent && never_went && failure.is_none() {
        tell!("{}", said::not_sent());
        return 1;
    }
    if read.jobs {
        tell!("{}", said::background_runs());
    }
    let reply = read.text;
    match (json, &failure) {
        (true, _) => out(&json!({
            "id": id,
            "reply": reply,
            "failure": failure.as_ref().map(|f| json!({
                "kind": f.kind,
                "said": said_failure(f),
            })),
        })),
        (false, Some(f)) => {
            if !reply.trim().is_empty() {
                say(&reply);
            }
            tell!("{}", said_failure(f));
        }
        // No reply: the standard output stays empty, the error output says so.
        (false, None) if reply.trim().is_empty() => tell!("{}", said::no_reply()),
        (false, None) => say(&reply),
    }
    match failure {
        Some(_) => 1,
        None => 0,
    }
}

/// Whether an engine is reached, waiting `HOST_LINK` at most for one to take the place of a host
/// that left (a window or a terminal that starts, a client that takes the folder); for a person,
/// one is started again after `ALONE` without any, as when the command began.
fn host_found(front: &Front, watch: &Watch, may_host: bool) -> bool {
    let start = Instant::now();
    let end = start + HOST_LINK;
    let mut started = false;
    loop {
        // The front end's own state first, then what it told: never one lock under the other
        // (its sink takes what was heard while it holds its own).
        if front.reached() && linked(&watch.heard().link) {
            return true;
        }
        // The user quit a1pa: none is started behind their back.
        if front.host_quit_by_user() {
            return false;
        }
        let other = matches!(watch.heard().link, Some(LinkState::OtherBuild { .. }));
        if may_host && !started && !other && start.elapsed() >= ALONE {
            started = alpaa_engine::command_line::hosted::start(front.data());
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        let changes = watch.heard().changes;
        watch.until(left.min(SOON), |h| h.changes != changes);
    }
}

/// Whether a turn's failure waits on the user (a limit or an outage is retried on its own).
pub(super) fn needs_user(kind: FailureKind) -> bool {
    !matches!(
        kind,
        FailureKind::Limit | FailureKind::Down | FailureKind::Unknown
    )
}

/// A failure in a line: what it is, in the terminal's words, then the provider's or the system's
/// own when it has some.
pub(super) fn said_failure(f: &Failure) -> String {
    // A folder that cannot be opened: named, in a1pa's own sentence.
    if let Some(folder) = &f.folder {
        return alpaa_engine::waiting::folder_gone_line(folder);
    }
    let what = match f.kind {
        FailureKind::Auth => texts::failure_auth(),
        FailureKind::Limit => texts::failure_limit(),
        FailureKind::Credit => texts::failure_credit(),
        FailureKind::Down => texts::failure_down(),
        FailureKind::Unknown => texts::failure_unknown(),
        FailureKind::Cut => texts::failure_cut(),
        FailureKind::Refused => texts::failure_refused(),
        FailureKind::NoConnector => texts::failure_no_connector(),
        FailureKind::Disk => texts::failure_disk(),
        FailureKind::Unreadable => texts::failure_unreadable(),
        FailureKind::Missing => texts::failure_missing(),
    };
    match texts::clean(f.text.trim()) {
        // Allocated: the line, once.
        words if words.is_empty() => what.to_string(),
        words => format!("{what} {words}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure says what it is in the terminal's words, then the provider's own.
    #[test]
    fn a_failure_says_what_it_is_then_the_providers_words() {
        let f = |kind, text: &str| Failure {
            kind,
            text: text.into(),
            connector: None,
            folder: None,
        };
        // In English, whatever another test draws in.
        crate::view::tests::in_english(|| {
            assert_eq!(
                said_failure(&f(FailureKind::NoConnector, "")),
                texts::failure_no_connector()
            );
            let said = said_failure(&f(FailureKind::Credit, "Your balance is too low."));
            assert!(said.starts_with(texts::failure_credit()) && said.ends_with("too low."));
            // A folder that cannot be opened: named, in a1pa's words alone.
            let gone = Failure {
                folder: Some(r"Z:\drive".into()),
                ..f(FailureKind::Down, "The folder cannot be opened.")
            };
            assert_eq!(
                said_failure(&gone),
                alpaa_engine::waiting::folder_gone_line(r"Z:\drive")
            );
        });
    }
}
