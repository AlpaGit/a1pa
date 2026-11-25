//! What a call's end means for the queue (`after`): what goes again, what waits, what switches
//! to another connector, and what the conversation says (AGENTS.md §3).

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{End, Pick, Stop};
use tokio_util::sync::CancellationToken;

use super::{Next, failure};
use crate::chat::{Chat, Range, switch};
use crate::conversations::now_ms;
use crate::limits::{self, Told};
use crate::{EngineEvent, Failure, FailureKind, Inner, Link};

/// How long a turn waits before asking a provider that was down again; it doubles with each
/// outage in a row, up to `RETRY_MAX`.
const RETRY: Duration = Duration::from_secs(20);
const RETRY_MAX: Duration = Duration::from_secs(300);

/// How a call ended, as the queue sees it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ended {
    Done,
    Stopped,
    /// The model refused, or the provider rejects the request as it is: asked again unchanged,
    /// it would fail alike.
    Refused,
    Down,
    /// Nothing tells what failed: retried as an outage, said as unknown.
    Unknown,
    Auth,
    Limit,
    Credit,
    /// The connector's program is not on this machine.
    Missing,
    /// A folder of the work cannot be opened: nothing started, no provider failed.
    Folder,
    /// The reply reached the output limit time and again: what it wrote stands.
    Cut,
}

/// A call's end: messages it never took go first next time; nothing is lost and nothing stays
/// stuck (AGENTS.md §3). `told`: the plan windows the call told; `anyway`: the user's own try
/// (it does not stretch the wait after an outage).
pub(super) fn after(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    end: End,
    halt: &CancellationToken,
    told: &[Told],
    anyway: bool,
) -> Next {
    let id = chat.id.clone();
    let ended = if halt.is_cancelled() {
        Ended::Stopped
    } else if end.ok {
        Ended::Done
    } else {
        match end.stop {
            Some(Stop::Fail) | None => Ended::Refused,
            // Lost without our stop: the call went away on its own; asked again later.
            Some(Stop::Down | Stop::Lost) => Ended::Down,
            Some(Stop::Unknown) => Ended::Unknown,
            Some(Stop::Auth) => Ended::Auth,
            Some(Stop::Limit) => Ended::Limit,
            Some(Stop::Credit) => Ended::Credit,
            Some(Stop::Missing) => Ended::Missing,
            Some(Stop::Folder) => Ended::Folder,
            Some(Stop::Cut) => Ended::Cut,
        }
    };
    // No call runs now: what the user sends before the next one answers no card (`approvals`).
    inner.approvals.ended(&chat.id);
    // An optimizing work's files measured again once it rests (`optimize::Since`).
    inner.optimizing_ended(&chat.id);
    {
        let mut st = chat.st.lock();
        st.inbox = None;
        let sent = std::mem::take(&mut st.sent);
        let taken = sent.len() - end.left.len().min(sent.len());
        let back: Vec<Range> = match ended {
            // What the call took is answered (or stopped by the user, or cut by the output
            // limit with all it wrote kept); the rest goes again.
            Ended::Done | Ended::Stopped | Ended::Cut => sent[taken..].to_vec(),
            // What it took is kept for a replay on another model; the rest goes on.
            Ended::Refused => {
                st.refused = sent[..taken].to_vec();
                sent[taken..].to_vec()
            }
            // Nothing was answered: all of it goes again, in order.
            Ended::Down
            | Ended::Unknown
            | Ended::Auth
            | Ended::Limit
            | Ended::Credit
            | Ended::Missing
            | Ended::Folder => sent,
        };
        let rest: Vec<Range> = st.wait.drain(..).collect();
        st.wait = back.into_iter().chain(rest).collect();
        st.answered = matches!(ended, Ended::Done);
        // The subagents this call left unfinished: named to the next calls when a usage limit
        // cut them (`cli_agents::cut_block`), until one that carried them answers or the user
        // stops it; a refusal keeps them for the replay on another model.
        let failed = std::mem::take(&mut st.agents_failed);
        st.agents_now.clear();
        let told = std::mem::take(&mut st.agents_told);
        match ended {
            Ended::Limit => {
                for f in crate::cli_agents::outermost(&failed) {
                    if !st.agents_cut.contains(&f) {
                        st.agents_cut.push(f);
                    }
                }
            }
            Ended::Done | Ended::Cut | Ended::Stopped if told => st.agents_cut.clear(),
            _ => {}
        }
        if matches!(ended, Ended::Done | Ended::Cut) {
            st.downs = 0;
            st.no_pdfs = false;
        }
    }
    let connector = Some(pick.connector.clone());
    match ended {
        // It answered: no limit holds that model now. Its windows may lift other models' too.
        Ended::Done | Ended::Cut => {
            inner.link(&pick.connector, Link::Connected);
            inner.unlimit(pick);
            inner.relimit(&pick.connector);
        }
        Ended::Limit => {}
        _ if !told.is_empty() => inner.relimit(&pick.connector),
        _ => {}
    }
    match ended {
        Ended::Done => {
            inner.convs.lock().update(&id, |m| m.updated = now_ms());
            Next::Go
        }
        Ended::Stopped => Next::Go,
        // It answered, at length: said, and the user goes on by asking.
        Ended::Cut => {
            inner.convs.lock().update(&id, |m| m.updated = now_ms());
            // Its sentence says it all: the stop reason under it is a1pa's own words.
            failure(inner, &id, FailureKind::Cut, String::new(), connector);
            Next::Go
        }
        Ended::Refused => {
            failure(inner, &id, FailureKind::Refused, end.text, connector);
            Next::Go
        }
        Ended::Down | Ended::Unknown => {
            let downs = {
                let mut st = chat.st.lock();
                st.downs = if anyway {
                    st.downs.max(1)
                } else {
                    st.downs.saturating_add(1)
                };
                st.downs
            };
            let wait = RETRY.saturating_mul(1 << (downs - 1).min(8)).min(RETRY_MAX);
            let kind = if ended == Ended::Unknown {
                FailureKind::Unknown
            } else {
                FailureKind::Down
            };
            failure(inner, &id, kind, end.text.clone(), connector);
            Next::Wait {
                why: end.text,
                // The limits' clock, which the wake-up waits on (`limits::now_ms`).
                until: crate::limits::now_ms() + wait.as_millis() as i64,
                limit: false,
            }
        }
        Ended::Auth => {
            inner.link(&pick.connector, Link::Disconnected);
            if switch::switch_from(inner, &id, pick, "signed out").is_some() {
                return Next::Go;
            }
            failure(inner, &id, FailureKind::Auth, end.text, connector);
            Next::Park
        }
        // The key works, it has no credit: another connector if the switch has one, else the
        // messages wait and the next one tries again (the user may have added credit).
        Ended::Credit => {
            if switch::switch_from(inner, &id, pick, "out of credit").is_some() {
                return Next::Go;
            }
            failure(inner, &id, FailureKind::Credit, end.text, connector);
            Next::Park
        }
        // Only the user can install it or fix its command: another connector if the switch
        // has one, else the messages wait and the next one tries again.
        Ended::Missing => {
            // An account says so in its card until its status is read again (an agent has its
            // own state, read with its models).
            let account = inner
                .config
                .read()
                .connectors
                .iter()
                .any(|c| c.id == pick.connector && c.kind.is_account());
            if account {
                inner.link(&pick.connector, Link::Missing);
            }
            if switch::switch_from(inner, &id, pick, "not installed").is_some() {
                return Next::Go;
            }
            failure(inner, &id, FailureKind::Missing, end.text, connector);
            Next::Park
        }
        // Nothing started and no provider failed: the turn waits for the folder, looked at again
        // on its own (`turns::wake_when_back`) rather than asked at an outage's growing pace.
        // Said as an outage is (the list's quiet mark, nothing that calls the user), its words
        // naming the folder; the waiting line names it in the user's language.
        // The failure names the folder too: what a stop leaves of the wait says it, not an
        // outage (`Failure::folder`).
        Ended::Folder => {
            // Allocated: the failure's words and the log's, once per wait; cloned, one each, as
            // is the folder, for the failure and the wait.
            let why = format!("The folder {} cannot be opened.", end.text);
            inner.emit(EngineEvent::Failure {
                id,
                failure: Failure {
                    kind: FailureKind::Down,
                    text: why.clone(),
                    connector,
                    folder: Some(end.text.clone()),
                },
            });
            Next::Folder {
                why,
                folder: end.text,
            }
        }
        // Set aside what the limit binds (the account, or this model), until it lifts.
        Ended::Limit => {
            let scope = limits::refusal_scope(&pick.model, told, &end.text);
            let until = inner.limit(pick, scope, told);
            if switch::switch_from(inner, &id, pick, "at its usage limit").is_some() {
                return Next::Go;
            }
            failure(inner, &id, FailureKind::Limit, end.text, connector);
            Next::Wait {
                why: "usage limit".into(),
                until: switch::free_at(inner, pick, until),
                limit: true,
            }
        }
    }
}
