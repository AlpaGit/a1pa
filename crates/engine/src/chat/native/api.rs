//! Smart-Compact off, on a connector without sessions of its own (an API key): the chat goes as
//! messages, cached as usual, and when it nears the model's window (the window less `ROOM`
//! tokens, half a small window) it is summarized once; the chat goes on from that summary and its
//! last messages, whole (docs/MEMORY.md §9 bis). A request the model still finds too long gets a
//! summary at once, and goes again, once (`super::too_long`). The summary is kept beside the
//! conversation's meta (`summary.json`, a few KB: what the next turns go on from), never in the
//! journal, which keeps every message as it was.

use std::sync::Arc;

use alpaa_core::{Ask, Block, End, Event, Past, Pick, Provider, Stop};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

use super::handoff::{Said, newest};
use crate::Inner;
use crate::chat::{Chat, TurnState};
use crate::context::{Call, Counts, Part, Spread, Weighed};

/// Tokens left free of the chat's history in the model's window: past that, it is summarized.
pub(crate) const ROOM: u64 = 33_000;
/// A window the provider does not tell, in tokens: a small one, so the chat stays within it.
const UNKNOWN: u64 = 32_768;
/// Bytes a token holds, as the history is measured (most text holds 3 to 4; a request found
/// too long anyway gets its summary at once): the turns' own estimate.
use crate::chat::fit::TOKEN_BYTES;

/// What a summary is asked, word for word, after the chat it replaces.
pub(crate) const TASK: &str = "Summary: this chat is about to outgrow the model's context, and \
will go on from what you write now in place of the messages in <chat>. Write it so the work goes \
on as well as if they were all still there: the user's requests, decisions, corrections and \
preferences, close to their words; what was done, found and decided, with names, numbers, paths \
and errors exactly; what is open or under way, and the next step. Drop nothing later work may \
need. Write only the summary.";

/// The summary a conversation goes on from: of its messages `[start, upto)`.
// Clone: the chat keeps it in RAM while its file is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Summary {
    #[serde(default)]
    pub start: u64,
    pub upto: u64,
    pub text: String,
}

impl Summary {
    /// How the chat's messages hold it: the first one.
    fn past(&self) -> Past {
        Past {
            user: true,
            // Allocated: the message the provider reads, once per turn.
            text: format!(
                "Summary of this chat's messages {} to {}, written when it outgrew the context \
                 (the recall tool reads any message word for word):\n\n{}",
                self.start,
                self.upto.saturating_sub(1),
                self.text
            ),
            mark: false,
        }
    }
}

fn path(inner: &Inner, id: &str) -> std::path::PathBuf {
    inner.paths.conversations().join(id).join("summary.json")
}

/// The bytes of history past which a chat is summarized, for a window of `context` tokens (0:
/// not told): the window less `ROOM` tokens, or half of it when it is small.
pub(crate) fn threshold(context: u64) -> u64 {
    let context = if context == 0 { UNKNOWN } else { context };
    (context - ROOM.min(context / 2)) * TOKEN_BYTES
}

/// A message as a provider reads it in the chat's history.
fn said_past(store: &crate::files::Store, s: &Said) -> Past {
    Past {
        user: matches!(s.kind, alpaa_core::Kind::User | alpaa_core::Kind::Note),
        // Allocated: owned by the call's list of messages, the files it names where they are on
        // this machine (`attach::for_model`).
        text: store.expand(&s.text).into_owned(),
        mark: false,
    }
}

/// The summary the chat goes on from: the one kept in RAM, else its file (kept in RAM then).
async fn kept(inner: &Inner, chat: &Chat) -> Option<Summary> {
    // Cloned: the turn reads it while the chat's state stays free for the rest.
    if let Some(s) = chat.st.lock().summary.clone() {
        return Some(s);
    }
    let bytes = tokio::fs::read(path(inner, &chat.id)).await.ok()?;
    match serde_json::from_slice::<Summary>(&bytes) {
        Ok(s) => {
            // Cloned: kept in RAM for the next turns.
            chat.st.lock().summary = Some(s.clone());
            Some(s)
        }
        Err(e) => {
            tracing::warn!(
                "conversation {}: its summary does not read ({e}); a new one is made when due",
                chat.id
            );
            None
        }
    }
}

/// The chat before message `first` as a provider without sessions reads it: the summary it goes
/// on from, if any, then its messages since, whole. Summarized first if it nears the window, or
/// if the model found the last request too long (`ChatState::shrink`); a summary that fails ends
/// the turn as the call would (`End`), asked again as it is.
pub(crate) async fn past(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    provider: &Arc<dyn Provider>,
    first: u64,
    halt: &CancellationToken,
) -> Result<Vec<Past>, End> {
    let summary = kept(inner, chat).await.filter(|s| s.upto <= first);
    let force = std::mem::take(&mut chat.st.lock().shrink);
    let from = summary.as_ref().map_or(0, |s| s.upto);
    let mut limit = threshold(provider.caps(&pick.model).context);
    if force {
        // Too long as it was measured: half of it this time.
        limit /= 2;
    }
    let base = summary.as_ref().map_or(0, |s| s.text.len() as u64);
    let (history, whole) = gather(chat, from, first, limit.saturating_sub(base));
    chat.st.lock().shrunk = force;
    // Forced (too long as it was), the history is summarized, unless there is none.
    if whole && (!force || history.is_empty()) {
        // Allocated: the call's messages, oldest first.
        let mut out: Vec<Past> = summary.iter().map(Summary::past).collect();
        out.extend(history.iter().rev().map(|s| said_past(&inner.files, s)));
        mark_last(&mut out);
        return Ok(out);
    }
    let budget = inner.config.read().handoff();
    // The last messages go on whole: the newest that fit the handoff's budget.
    let mut tail_bytes = 0;
    let tail = history
        .iter()
        .take_while(|s| {
            tail_bytes += s.text.len();
            tail_bytes <= budget
        })
        .count();
    let upto = match tail {
        0 => first,
        n => history[n - 1].id,
    };
    let older = &history[tail..];
    if older.is_empty() && summary.is_none() {
        // Nothing older than what goes on whole: nothing to summarize.
        // Allocated: the call's messages, oldest first.
        let mut out: Vec<Past> = history
            .iter()
            .rev()
            .map(|s| said_past(&inner.files, s))
            .collect();
        mark_last(&mut out);
        return Ok(out);
    }
    let (text, start) =
        summarize(inner, chat, pick, provider, &summary, older, limit, halt).await?;
    let made = Summary { start, upto, text };
    match serde_json::to_vec(&made) {
        Ok(bytes) => inner.saver.put(path(inner, &chat.id), bytes),
        Err(e) => tracing::error!("conversation {}: the summary not kept: {e}", chat.id),
    }
    // Allocated: the call's messages, oldest first.
    let mut out = vec![made.past()];
    out.extend(
        history[..tail]
            .iter()
            .rev()
            .map(|s| said_past(&inner.files, s)),
    );
    mark_last(&mut out);
    // Kept in RAM for the next turns (its file is written meanwhile).
    chat.st.lock().summary = Some(made);
    Ok(out)
}

/// The next turn reads the cache up to the history's last message of the user's (a wire marks
/// the user's messages; the agent's go as its own output).
fn mark_last(out: &mut [Past]) {
    if let Some(last) = out.iter_mut().rev().find(|p| p.user) {
        last.mark = true;
    }
}

/// The messages in `[from, first)`, newest first, read back while their bytes stay within
/// `limit` (one past it at most); and whether they all were (the history goes whole).
fn gather(chat: &Chat, from: u64, first: u64, limit: u64) -> (Vec<Said>, bool) {
    let read = newest(&chat.mem, from, first, u64::MAX, limit, u64::MAX);
    let bytes: u64 = read.iter().map(|s| s.text.len() as u64).sum();
    (read, bytes <= limit)
}

/// One summary of `before` (the previous summary) and `older` (newest first), within `room`
/// bytes (what the model's window takes); and the first message it covers. Its usage is counted
/// as a compaction's.
#[allow(clippy::too_many_arguments)]
async fn summarize(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    provider: &Arc<dyn Provider>,
    before: &Option<Summary>,
    older: &[Said],
    room: u64,
    halt: &CancellationToken,
) -> Result<(String, u64), End> {
    // Allocated: the chat the summary replaces, line by line, newest first, once per summary.
    let mut lines: Vec<String> = Vec::new();
    let mut bytes = before.as_ref().map_or(0, |s| s.text.len() as u64);
    let mut start = older.first().map_or(0, |s| s.id);
    for s in older {
        let line = format!("{}|{}: {}\n", s.id, s.kind.tag(), s.text);
        bytes += line.len() as u64;
        if bytes > room {
            break;
        }
        start = s.id;
        lines.push(line);
    }
    // The previous summary goes in only if every message after it does: else the summary would
    // claim a stretch it skipped.
    let joined = before
        .as_ref()
        .filter(|b| lines.len() == older.len() && older.last().is_none_or(|s| s.id == b.upto));
    if let Some(b) = joined {
        start = b.start;
    } else if older.len() > lines.len() || before.is_some() {
        tracing::info!(
            "conversation {}: messages before {start} do not fit the summary; recall reads them",
            chat.id
        );
    }
    // Allocated: the one block the call sends.
    let mut text = String::from("<chat>\n");
    if let Some(b) = joined {
        // Allocated: the previous summary's head, once.
        text.push_str(&format!(
            "Summary of messages {} to {}:\n{}\n",
            b.start,
            b.upto.saturating_sub(1),
            b.text
        ));
    }
    for line in lines.iter().rev() {
        text.push_str(line);
    }
    text.push_str("</chat>\n");
    // Allocated: the call owns its prompt.
    let system: std::sync::Arc<str> = inner.config.read().rules.as_str().into();
    // Where its context goes: the user's instructions, the history, the task.
    let mut spread = Spread::of(Call::Summary, 0);
    spread.add(Part::System, system.len());
    spread.add(Part::Memory, text.len());
    spread.add(Part::Task, TASK.len());
    let ask = Ask {
        // Cloned: the call owns its pick.
        pick: pick.clone(),
        system,
        // Allocated: the call owns its two blocks.
        blocks: vec![Block::new(text, true), Block::new(TASK, false)],
        imgs: Vec::new(),
        tools: None,
        // A summary: the turn waits on it, but a rejection must only delay it.
        foreground: false,
    };
    let (ev_tx, mut ev_rx) = unbounded_channel();
    let (_in_tx, in_rx) = unbounded_channel();
    inner.turn_state(&chat.id, TurnState::Settling);
    // Cloned: a token shares its cancellation; the call owns its handle.
    let end = provider.call(ask, ev_tx, in_rx, halt.clone()).await;
    // The speed the provider says it served, told before the usage (else the one asked).
    let mut ran: Option<Option<String>> = None;
    let mut counts = Counts::default();
    while let Ok(ev) = ev_rx.try_recv() {
        match ev {
            Event::Speed { ran: r, .. } => ran = Some(r),
            Event::Usage(u) => {
                counts.see(u);
                let speed = ran.as_ref().map_or(pick.speed.as_deref(), Option::as_deref);
                let micros = inner.cost_at(pick, speed, &u);
                // The summary the agent's own context waits on: a compaction, as Smart-Compact's.
                let about = crate::tally::About {
                    conversation: Some(&chat.id),
                    // The API's own summary, Smart-Compact off: not Smart-Compact's.
                    purpose: crate::tally::Purpose::Other,
                };
                inner.count(pick, speed, u, micros, about);
                inner.save_usage();
                inner.emit_connectors();
            }
            _ => {}
        }
    }
    inner.told_side(
        pick,
        Weighed {
            id: &chat.id,
            spread,
        },
        counts,
    );
    if !end.ok {
        return Err(end);
    }
    let text = end.text.trim();
    if text.is_empty() {
        // Nothing to go on from: asked again, as an outage is.
        return Err(End::failed(Stop::Down, "The summary came back empty."));
    }
    // Allocated: the summary, kept as the next turns' first message.
    Ok((text.to_string(), start))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chat is summarized once its history passes the window less 33 000 tokens (half a
    /// small window), counted at 3 bytes a token; a window not told counts as a small one.
    #[test]
    fn the_threshold_is_the_window_less_its_room() {
        assert_eq!(threshold(200_000), 167_000 * 3);
        assert_eq!(threshold(40_000), 20_000 * 3);
        assert_eq!(threshold(0), 16_384 * 3);
    }
}
