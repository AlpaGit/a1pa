//! A single provider call and its effect on the queue.

mod end;
mod stream;

use std::sync::Arc;

use alpaa_core::{End, Stop};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

use super::{Chat, Range, TurnState, native, switch};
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

/// One call. Returns `Go` when it was stopped too: the turns look at `halt` themselves.
pub(super) async fn call(inner: &Arc<Inner>, chat: &Arc<Chat>, halt: &CancellationToken) -> Next {
    let id = chat.id.clone();
    // A freshly sent message can try once even while usage information is stale.
    let anyway = std::mem::take(&mut chat.st.lock().anyway);
    // A command the user ran goes whole with this call (`bang`), in the journal's order.
    {
        let mut st = chat.st.lock();
        for r in std::mem::take(&mut st.carry) {
            let at = st.wait.partition_point(|w| w.0 < r.0);
            st.wait.insert(at, r);
        }
    }
    // Copied: a few pairs, looked at out of the chat's lock.
    let waiting = chat.st.lock().wait.clone();
    if waiting.is_empty() {
        return Next::Go;
    }
    // Before it looks for a connector: those that ask learn that none can answer too.
    inner.asked_in(chat, &waiting);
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
    inner.asked_in(chat, &msgs);
    let skills = inner
        .skills_for_call(&id, &pick, provider.as_ref(), halt)
        .await;
    let pages = reader.pdf_pages;
    let (ask, context, skills) = native::ask(
        inner,
        chat,
        &pick,
        &provider,
        &msgs,
        &mut reader,
        skills,
        prepared.as_ref(),
    )
    .await;
    let window = provider.caps(&pick.model).context;
    let pages = pages.saturating_sub(reader.pdf_pages);
    let mut spread = crate::context::of_ask(&ask, window, pages, skills);
    spread.add(
        crate::context::Part::Memory,
        context.past.iter().map(|p| p.text.len()).sum(),
    );
    // Where its context goes, told before the call: a coding agent's CLI adds its own, read from
    // the call's actual resolved working directory (never an unavailable raw path).
    let coding = inner.coding_cli(&id, &pick, provider.as_ref());
    // Owned: passed to blocking instruction-file scanning and reused for rate-learning below.
    let cwd = ask
        .tools
        .as_ref()
        .and_then(|t| t.work())
        .map(|w| w.cwd().to_path_buf());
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
    // A resumed session may also contain history the CLI has kept.
    if let Some(counts) = seen.counts()
        && inner.counts_requests(&pick)
    {
        inner.counted(
            chat,
            &pick,
            spread,
            counts,
            coding,
            context.native.is_none(),
            files,
            cwd.as_deref(),
        );
    } else {
        inner.uncounted(chat, &spread);
    }
    if native::after(inner, chat, &context)
        || (!seen.logged
            && !seen.streamed
            && !halt.is_cancelled()
            && native::too_long(chat, &context, &end))
    {
        again(chat);
        return Next::Go;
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
    after(inner, chat, &pick, end, halt, &seen.told, anyway)
}

/// Retry with a new session or fewer whole messages.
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
