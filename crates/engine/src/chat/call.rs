//! One call to a model (docs/MEMORY.md §7): the view settled, the pick chosen, the messages
//! whole after the view; then what its end means for the queue.

mod end;
mod stream;

use std::sync::Arc;

use alpaa_core::{End, Stop};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

use super::settle::settle;
use super::{Chat, Range, TurnState, ask, native, switch};
use crate::attach::Reader;
use crate::{EngineEvent, Failure, FailureKind, Inner};
use end::after;
use stream::{Seen, on_event};

/// What the turns do after a call.
pub(super) enum Next {
    /// Go on with what waits.
    Go,
    /// Nothing to do until something changes: a reconnection, a connector added, another model
    /// picked. What waits stays queued.
    Park,
    /// Ask again on its own at `until` (ms since the epoch).
    Wait {
        why: String,
        until: i64,
        limit: bool,
    },
}

fn failure(inner: &Inner, id: &str, kind: FailureKind, text: String, connector: Option<String>) {
    inner.emit(EngineEvent::Failure {
        id: id.to_string(),
        failure: Failure {
            kind,
            text,
            connector,
        },
    });
}

/// While a turn settles, if no compactor can take a call (all signed out, at their limit or
/// gone), the summaries it waits on can't come: the turn says why, as its own call would, and
/// waits for what repairs it (a reconnection, the reset, another model). What waits stays queued.
pub(super) fn no_compactor(inner: &Arc<Inner>, id: &str) -> Option<Next> {
    if !inner.compactor_picks(id).is_empty() {
        return None;
    }
    let Some(pick) = inner.pick_of(id) else {
        failure(inner, id, FailureKind::NoConnector, String::new(), None);
        return Some(Next::Park);
    };
    let connector = Some(pick.connector.clone());
    if let Some(until) = inner.limited_for(&pick) {
        failure(inner, id, FailureKind::Limit, String::new(), connector);
        return Some(Next::Wait {
            why: "usage limit".into(),
            until: switch::free_at(inner, &pick, until),
            limit: true,
        });
    }
    let kind = if inner.provider(&pick.connector).is_none() {
        FailureKind::NoConnector
    } else {
        FailureKind::Auth
    };
    failure(inner, id, kind, String::new(), connector);
    Some(Next::Park)
}

/// One call. Returns `Go` when it was stopped too: the turns look at `halt` themselves.
pub(super) async fn call(inner: &Arc<Inner>, chat: &Arc<Chat>, halt: &CancellationToken) -> Next {
    let id = chat.id.clone();
    // A message the user just wrote, or a model just picked: asked once even at a usage limit,
    // and so is a summary the turn waits on (`compactor_picks`).
    let anyway = {
        let mut st = chat.st.lock();
        let anyway = std::mem::take(&mut st.anyway);
        st.compact_once = anyway;
        anyway
    };
    // A command the user ran goes whole with this call (`bang`), in the journal's order.
    {
        let mut st = chat.st.lock();
        for r in std::mem::take(&mut st.carry) {
            let at = st.wait.partition_point(|w| w.0 < r.0);
            st.wait.insert(at, r);
        }
    }
    // A change of Smart-Compact since the last turn is kept where it falls (`smart`).
    inner.smart_check(&id);
    let compacts = inner.compacts(&id);
    // What the conversation's model reads, the model most calls go on: where its messages start.
    let likely = Reader::for_chat(inner, &id);
    let settled = if compacts {
        settle(inner, chat, halt, likely).await
    } else {
        // Off: no summary to wait for; the messages go as they are.
        let first = chat.st.lock().wait.first().map(|m| m.0);
        first.ok_or(Next::Go)
    };
    chat.st.lock().compact_once = false;
    let mut from = match settled {
        Ok(from) => from,
        Err(next) => return next,
    };
    let Some(mut pick) = switch::choose_pick(inner, &id) else {
        failure(inner, &id, FailureKind::NoConnector, String::new(), None);
        return Next::Park;
    };
    // A model at its usage limit (its account's, or its own) is not asked until it resets:
    // another connector if the switch has one, else the queue waits for the reset. Unless the
    // user just wrote: a refused request costs nothing, and the limit may be gone (an early
    // reset, usage bought) without a window telling it.
    if let Some(until) = inner.limited_for(&pick) {
        match switch::switch_from(inner, &id, &pick, "at its usage limit") {
            Some(next) => pick = next,
            None if anyway => {}
            None => {
                // Said as the refusal itself would say it: the list's marks go by the failure
                // shown, and a turn that never reached the provider is out of usage all the same.
                // Owned: the failure names its connector.
                let connector = Some(pick.connector.clone());
                failure(inner, &id, FailureKind::Limit, String::new(), connector);
                return Next::Wait {
                    why: "usage limit".into(),
                    until: switch::free_at(inner, &pick, until),
                    limit: true,
                };
            }
        }
    }
    let Some(provider) = inner.provider(&pick.connector) else {
        failure(
            inner,
            &id,
            FailureKind::NoConnector,
            String::new(),
            Some(pick.connector.clone()),
        );
        return Next::Park;
    };
    let mut reader = Reader::of(inner, &id, provider.as_ref(), &pick);
    // The pick may have moved since the mode was chosen (the switch just now, or the user while
    // the turn waited for its summaries): Smart-Compact follows the model this call goes on
    // (`smart::suits`). Back on, nothing written before waits (docs/MEMORY.md §9 bis).
    inner.smart_check(&id);
    let was = compacts;
    let compacts = inner.compacts(&id);
    // Another model than the conversation's (the switch chose it) may measure the messages
    // otherwise: they start where it gets them whole (`settle::start`).
    if compacts && (!was || reader.tools != likely.tools) {
        from = match settle(inner, chat, halt, reader).await {
            Ok(from) => from,
            Err(next) => return next,
        };
    }
    // A request with these messages' PDFs was refused: this one names them only, until a call
    // answers.
    let no_pdfs = chat.st.lock().no_pdfs;
    if no_pdfs {
        reader.pdf_bytes = 0;
        reader.pdf_pages = 0;
    }
    // Ensure local linked folders exist (creating missing ones when possible, skipping any that
    // still cannot be opened) before draining the queue so a Stop here leaves `wait` intact for
    // draft. Remote OpenCode servers resolve their own folders on the remote host.
    let prepared = if inner.uses_local_folders(&pick.connector)
        && (!provider.modes(&pick.model).is_empty() || inner.python_only(&id))
    {
        match inner.prepare_folders(&id, halt).await {
            Some(prepared) => Some(prepared),
            None => return Next::Go,
        }
    } else {
        None
    };
    let msgs: Vec<Range> = {
        let mut st = chat.st.lock();
        let msgs: Vec<Range> = st.wait.drain(..).collect();
        st.sent = msgs.clone();
        msgs
    };
    let skills = inner
        .skills_for_call(&id, &pick, provider.as_ref(), halt)
        .await;
    // Smart-Compact on: the view and the messages whole after it; off: the agent's own context
    // (docs/MEMORY.md §9 bis).
    // The last turn ran on this same pick, Smart-Compact on, and this one's messages go whole
    // from where it left the journal: a session its provider kept holds all the view's new
    // lines stand for. A message whose start went into the view (too many waiting), or
    // anything logged meanwhile, and the session starts anew.
    let continues = {
        let mut st = chat.st.lock();
        let left = st.last_turn.take();
        left.is_some_and(|(p, end)| {
            p == pick && end == from && msgs.first().is_none_or(|r| r.0 == from)
        })
    };
    let (ask, spread, off) = if compacts {
        let (ask, spread) = ask::smart(
            inner,
            chat,
            &pick,
            &provider,
            &msgs,
            from,
            &mut reader,
            skills,
            continues,
            prepared.as_ref(),
        );
        (ask, spread, None)
    } else {
        // The PDF pages the reader lets in, for the spread's attached files.
        let pages = reader.pdf_pages;
        match native::ask(
            inner,
            chat,
            &pick,
            &provider,
            &msgs,
            &mut reader,
            halt,
            skills,
            prepared.as_ref(),
        )
        .await
        {
            Ok((ask, off)) => {
                let window = provider.caps(&pick.model).context;
                let pages = pages.saturating_sub(reader.pdf_pages);
                let spread = crate::context::of_ask(&ask, window, pages);
                (ask, spread, Some(off))
            }
            Err(mut end) => {
                // Its summary failed or was stopped: no model got the messages, all go again
                // (or back to the draft on a stop).
                end.left = msgs.iter().map(|_| alpaa_core::Say::default()).collect();
                return after(inner, chat, &pick, end, halt, &[], anyway);
            }
        }
    };

    // Where its context goes, told before the call: a coding agent's CLI adds its own, read from
    // the call's actual resolved working directory (never an unavailable raw path).
    let coding = inner.coding_cli(&id, &pick, provider.as_ref());
    // Owned: passed to blocking instruction-file scanning and reused for rate-learning below.
    let cwd = ask
        .tools
        .as_ref()
        .and_then(|t| t.work())
        .map(|w| w.cwd().to_path_buf());
    let mut spread = spread;
    inner
        .weighed(chat, &pick, &mut spread, coding, cwd.clone())
        .await;
    let pdfs = ask.imgs.iter().any(|i| i.mime == alpaa_core::PDF);
    // Images or PDFs, whose tokens a1pa only estimates: their count teaches no rate.
    let files = !ask.imgs.is_empty();
    let (ev_tx, mut ev_rx) = unbounded_channel();
    let (in_tx, in_rx) = unbounded_channel();
    {
        let mut st = chat.st.lock();
        st.inbox = Some(in_tx);
        st.reader = reader;
        st.calls += 1;
    }
    // From now on a crash cuts the call: the next engine resumes it (`resume`).
    inner.waits.fly(&id, &inner.saver);
    inner.turn_state(&id, TurnState::Running);
    inner.promote_pending(&id, None);
    // Answers to its agent's questions an earlier call did not take: this one takes them.
    inner.offer_answers(&id);
    // A turn comes before a compaction at rest: its session changes.
    native::idle::disarm(&id);
    // A list a former call told belongs to that call: a new agent starts without one.
    if chat
        .todos_told
        .swap(false, std::sync::atomic::Ordering::Relaxed)
    {
        inner.emit(EngineEvent::Todos {
            // Copied: the event owns the id.
            id: id.clone(),
            todos: Vec::new(),
        });
    }
    let fut = provider.call(ask, ev_tx, in_rx, halt.clone());
    tokio::pin!(fut);
    let mut seen = Seen::default();
    let end: End = loop {
        tokio::select! {
            Some(ev) = ev_rx.recv() => on_event(inner, chat, &pick, ev, &mut seen),
            end = &mut fut => break end,
        }
    };
    while let Ok(ev) = ev_rx.try_recv() {
        on_event(inner, chat, &pick, ev, &mut seen);
    }
    // What the count holds beyond the parts is the CLI's own only for a fresh call: a session
    // (Smart-Compact off) also holds its history. An agent that says its turn's usage in all
    // tells no request's context: not counted.
    if let Some(counts) = seen.counts()
        && inner.counts_requests(&pick)
    {
        inner.counted(
            chat,
            &pick,
            spread,
            counts,
            coding,
            off.is_none(),
            files,
            cwd.as_deref(),
        );
    } else {
        inner.uncounted(chat, &spread);
    }
    // Smart-Compact off on an API, a request too long goes again on a shorter history first: the
    // PDFs stay while the summary can make room.
    if let Some(off) = &off
        && (native::after(inner, chat, off) || native::too_long(chat, off, &end))
    {
        again(chat);
        return Next::Go;
    }
    // A session large enough is compacted shortly before its cache expires, unless a turn
    // comes first (Claude Code, Smart-Compact off).
    if end.ok && off.as_ref().is_some_and(|o| o.native.is_some()) {
        native::idle::arm(inner, &id, &pick, seen.context);
    }
    // Refused with its PDFs before it showed or did anything (too long for the model, too many
    // pages, a PDF it could not read): it goes again at once, the PDFs named only, once.
    if pdfs && !seen.logged && !seen.streamed && !halt.is_cancelled() && refused_pdfs(&end) {
        tracing::info!("turn {id}: refused with its PDFs, asked again without them");
        if !seen.told.is_empty() {
            inner.relimit(&pick.connector);
        }
        again(chat);
        let mut st = chat.st.lock();
        st.no_pdfs = true;
        // Asked again at once even at a usage limit, as this call was.
        st.anyway = anyway;
        return Next::Go;
    }
    // Where this turn left the journal, its reply logged: the next one may go on from there.
    if compacts {
        // Copied: the state keeps the pick for the next turn (a few short ids).
        chat.st.lock().last_turn = Some((pick.clone(), chat.mem.count()));
    }
    after(inner, chat, &pick, end, halt, &seen.told, anyway)
}

/// Smart-Compact off, a call that could not go as it was (the session it was to resume is gone,
/// or the request was too long for the model): what it was sent goes again at once, on a new
/// session handed what it should know, or on a summary.
fn again(chat: &Chat) {
    let mut st = chat.st.lock();
    st.inbox = None;
    let sent = std::mem::take(&mut st.sent);
    let rest: Vec<Range> = st.wait.drain(..).collect();
    // Allocated: the queue, what was sent first, as it was.
    st.wait = sent.into_iter().chain(rest).collect();
}

/// Whether `end` is a refusal a request's PDFs may have caused.
fn refused_pdfs(end: &End) -> bool {
    !end.ok
        && matches!(end.stop, Some(Stop::Fail) | None)
        && (alpaa_connectors::too_long(&end.text)
            // Allocated: the refusal's words in lower case, once, for a call that failed.
            || end.text.to_ascii_lowercase().contains("pdf"))
}
