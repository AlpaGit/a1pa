//! Starting fresh with the key points: a new conversation that carries on from another, opened by
//! a brief of what matters for what comes next (decisions and their reasons, the user's rules,
//! the facts and where things stand, what is left to do, the files in play). The brief is written
//! by the conversation's model from what it holds, as a side question is (docs/MEMORY.md §8 bis:
//! a hidden branch at its end, no tool, nothing logged), then shown to the user, who may change
//! it before anything is made. The new conversation opens with a `note` (the kind imports open
//! with), takes the old one's folders, model and account, mode and Smart-Compact, is titled at
//! once from the old one's title ("Continued: …", no model call), and names the conversation it
//! carries on from (`Meta::carries_on`); the old one is left as it is.

mod brief;
pub mod said;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::chat::HEAD;
use crate::conversations::Meta;
use crate::side::SideFailure;
use crate::{Engine, EngineEvent, Inner};

pub use brief::{Brief, BriefState, BriefUpdate, MAX, bounded, note, note_head, read_note};
pub(crate) use brief::{NOTE_HEAD, NOTE_TAIL, UNTITLED};

/// What the model is asked, in English, the only place it is written.
pub const BRIEF: &str = concat!(
    "The user wants to start a fresh conversation that carries on from this one. Write the brief ",
    "that will open it: only what the next conversation needs, drawn from the whole chat. Keep, ",
    "in this order, under short headings: the decisions taken, ",
    "each with its reason; the rules and preferences the user gave; the facts established and ",
    "where things stand now; what is left to do and the open questions, with any TEMP: marks ",
    "named in the conversation or listed right after this; the files and folders in play, by ",
    "their paths as the chat names ",
    "them (never name the folder you run in: it is not the conversation's). ",
    "Leave out what no ",
    "longer matters: ideas dropped, back and forth, greetings. Write it for the agent that will ",
    "read it, in the language of the conversation, in at most about 4000 bytes (a non-ASCII ",
    "character counts 2 to 4). Answer with the brief alone, no preamble. ",
    crate::words::plain_writing!()
);

/// What comes before the latest messages, given whole after the instruction.
const LATEST: &str = "\n\nThe chat's latest messages, whole, for where things stand:\n\n";

/// How many bytes of the latest messages go whole: the last ones, never cut, within this.
const LATEST_BYTES: usize = 32 * 1024;

/// How many of the latest messages are looked at, at most.
const LATEST_LOOKED: usize = 400;

/// The drafts' writer of a brief that could not open its conversation (`fresh_start`): none of
/// the interfaces', so each merges it with its field.
const NOTE_WRITER: crate::drafts::Writer = crate::drafts::Writer::MAX;

/// How often the brief being written is told (AGENTS.md §3, "Streaming").
const PACE: std::time::Duration = std::time::Duration::from_millis(50);

/// The briefs being written, by conversation, with what stops each.
#[derive(Default)]
pub struct Briefs {
    running: Mutex<HashMap<String, (u64, CancellationToken)>>,
    next: AtomicU64,
}

/// How a brief's call ended, as its conversation's briefs say it.
#[derive(Debug, PartialEq)]
enum End {
    /// Still the one asked: it tells how it ended.
    Current,
    /// Another brief of the conversation took its place: that one tells.
    Replaced,
    /// The user stopped it.
    Stopped,
}

impl Briefs {
    /// A brief starts for `id`: the one before it stops (asked again).
    fn start(&self, id: &str) -> (u64, CancellationToken) {
        let n = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let stop = CancellationToken::new();
        // The token's share is kept to stop it; the id owned by the map.
        if let Some((_, before)) = self
            .running
            .lock()
            .insert(id.to_string(), (n, stop.clone()))
        {
            before.cancel();
        }
        (n, stop)
    }

    /// Brief `n` of `id` ended.
    fn end(&self, id: &str, n: u64) -> End {
        let mut running = self.running.lock();
        match running.get(id) {
            Some((m, _)) if *m == n => {
                running.remove(id);
                End::Current
            }
            Some(_) => End::Replaced,
            None => End::Stopped,
        }
    }

    fn stop(&self, id: &str) {
        if let Some((_, stop)) = self.running.lock().remove(id) {
            stop.cancel();
        }
    }
}

/// Whether a fresh start is offered from conversation `meta`, `count` messages long as the
/// interface knows it (None: not read yet): one that holds something (or may), never a room, which
/// holds no turn to carry on. The same rule in every interface.
pub fn offered(meta: &Meta, count: Option<u64>) -> bool {
    meta.room.is_none() && count.is_none_or(|n| n > 0)
}

/// The conversation that carries on from `id` (the latest, out of the trash), for the old one's
/// link.
pub fn next_of<'a>(list: &'a [Meta], id: &str) -> Option<&'a Meta> {
    list.iter()
        .filter(|m| m.carries_on.as_deref() == Some(id) && m.trashed.is_none())
        .max_by_key(|m| m.created)
}

/// The latest messages of `mem`, whole, each as the view writes one (`kind: text`), apart by a
/// blank line, oldest first: as many as fit in `LATEST_BYTES`, never one cut. Empty: none fits.
fn latest(mem: &alpaa_memory::Memory) -> String {
    // Allocated: the messages read, kind and text, a few per brief.
    let mut taken: Vec<(Kind, String)> = Vec::new();
    let (mut size, mut looked) = (0, 0);
    let mut last = mem.count();
    // The conversation's own words only (a tool's steps and results are left out, as a handoff
    // leaves them); one too large to fit is passed over, never cut; a few hundred looked at most.
    while last > 0 && looked < LATEST_LOOKED && size < LATEST_BYTES {
        looked += 1;
        let mut first = last - 1;
        while first > 0 && mem.message(first - 1).is_some_and(|r| r.more) {
            first -= 1;
        }
        let Some(kind) = mem.message(first).map(|r| r.kind) else {
            break;
        };
        let at = (first, last);
        last = first;
        if matches!(kind, Kind::Tool | Kind::Echo) {
            continue;
        }
        let text = mem.say(at.0, at.1).0;
        let more = text.len() + kind.tag().len() + 4;
        if size + more > LATEST_BYTES {
            continue;
        }
        size += more;
        taken.push((kind, text));
    }
    // Allocated: the messages joined, once per brief.
    let mut out = String::new();
    for (kind, text) in taken.iter().rev() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(kind.tag());
        out.push_str(": ");
        out.push_str(text);
    }
    out
}

fn tell(inner: &Inner, id: &str, update: BriefUpdate) {
    inner.emit(EngineEvent::Brief {
        // Copied into the event, which crosses to the front ends.
        id: id.to_string(),
        update,
    });
}

impl Engine {
    /// Writes the brief of conversation `id` for a fresh start, told as it comes
    /// (`EngineEvent::Brief`): the conversation as a side question reads it, then, with
    /// Smart-Compact on, its latest messages whole. Asked again, the one before it stops; one that
    /// passes `MAX` is cut there and stops.
    pub fn fresh_brief(&self, id: &str) {
        // TEMP: the phone's own dialog to write and change the brief (waits for: the
        // coordinator's call on the phone's share of item 56; the page shows the note and its
        // links meanwhile).
        let (n, stop) = self.inner.briefs.start(id);
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call.
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            // The latest messages whole, after the instruction: a view holds them only summarized
            // (with Smart-Compact off, the history handed over has them whole already).
            // Read off the runtime's threads: up to 32 KB from the journal's files.
            let chat = match inner.compacts(&id) {
                true => inner.chat(&id).await,
                false => None,
            };
            let tail = match chat {
                Some(c) => tokio::task::spawn_blocking(move || latest(&c.mem))
                    .await
                    .ok(),
                None => None,
            };
            // The work left waiting in its folders (its TEMP markers), for the brief to carry:
            // right after the ask, before the latest messages, never read as one of them.
            let marks = inner.unfinished_block(&id, true, false).unwrap_or_default();
            // Allocated: the call's messages, once per brief.
            let turn = match tail.filter(|t| !t.is_empty()) {
                Some(tail) => format!("{HEAD}{BRIEF}{marks}{LATEST}{tail}"),
                None => format!("{HEAD}{BRIEF}{marks}"),
            };
            let told = Mutex::new(None::<std::time::Instant>);
            // What a brief past its bound came to, kept when it is cut there.
            let over: Mutex<Option<String>> = Mutex::new(None);
            let send = |said: Option<&str>| {
                let Some(text) = said else {
                    // A new attempt starts over: what the failed one wrote goes.
                    tell(&inner, &id, BriefUpdate::Text(String::new()));
                    return;
                };
                if text.len() > MAX {
                    // Allocated: the brief as it is cut, once.
                    *over.lock() = Some(bounded(text).into_owned());
                    stop.cancel();
                    return;
                }
                let mut last = told.lock();
                if last.is_some_and(|t| t.elapsed() < PACE) {
                    return;
                }
                *last = Some(std::time::Instant::now());
                let ready = &text[..crate::stream::ready_len(text)];
                // Allocated: the event owns the words so far.
                tell(&inner, &id, BriefUpdate::Text(ready.to_string()));
            };
            let history = crate::side::History::Widest;
            let written = crate::side::aside(&inner, &id, turn, history, &|_| {}, &send);
            let answer = tokio::select! {
                a = written => Some(a),
                _ = stop.cancelled() => None,
            };
            let cut = over.lock().take();
            let update = match (inner.briefs.end(&id, n), answer, cut) {
                // Another brief took its place: that one tells.
                (End::Replaced, ..) => return,
                (_, _, Some(cut)) => BriefUpdate::Done(cut),
                (End::Stopped, ..) | (_, None, _) => BriefUpdate::Failed(None),
                (End::Current, Some(Ok(text)), None) if !text.trim().is_empty() => {
                    // Allocated: the brief, kept by the front end that shows it.
                    BriefUpdate::Done(bounded(&text).into_owned())
                }
                (End::Current, Some(Ok(_)), None) => BriefUpdate::Failed(Some(SideFailure::Down)),
                (End::Current, Some(Err(why)), None) => BriefUpdate::Failed(Some(why)),
            };
            tell(&inner, &id, update);
        });
    }

    /// Stops the brief being written for `id`.
    pub fn fresh_stop(&self, id: &str) {
        self.inner.briefs.stop(id);
    }

    /// A new conversation that carries on from `id`, opened by `brief` in a note: the old one's
    /// folders, model and account (chosen by hand or not), mode, Smart-Compact, review, automatic
    /// answers and the agent's profile, and its link to it. The old one is left as it is, even in
    /// the trash. None: no such conversation, or an empty brief.
    pub fn fresh_start(&self, id: &str, brief: String) -> Option<Meta> {
        // As a message is sent: its blank lines first and its trailing blanks go, the indent of
        // its first line kept (a code block may open it).
        let brief = crate::conversations::as_sent(&brief);
        if brief.trim().is_empty() {
            return None;
        }
        let (meta, title) = {
            let mut convs = self.inner.convs.lock();
            // A room holds no turn to carry on.
            let old = convs.get(id).filter(|m| m.room.is_none())?;
            // Copied: the new conversation takes these from the old one (a few short values),
            // and its note names the old one by its title.
            let (pick, folders, title) = (old.pick.clone(), old.folders.clone(), old.title.clone());
            let (mode, on, review, answers, by_hand, unreleased, web, subagents) = (
                old.mode,
                old.smart.on,
                old.review,
                old.auto_answers,
                old.by_hand,
                old.unreleased,
                old.web,
                old.subagents,
            );
            // Plan as the user turned it on goes on with the mode it goes back to; its plan stays
            // with the old conversation.
            let plan = old.plan.map(|p| crate::plus::plan::PlanWait {
                back: p.back,
                ready: None,
            });
            // Copied: the profile holds where it was chosen, its connector with it.
            let profile = old.profile.clone();
            let made = convs.create(pick, None, said::named(&title), folders);
            let meta = convs.update(&made.id, |m| {
                m.mode = mode;
                m.plan = plan;
                m.smart.on = on;
                m.review = review;
                // The user's word on the provider's web search goes on too.
                m.web = web;
                // The feature not yet in production goes on with its work.
                m.unreleased = unreleased;
                m.auto_answers = answers;
                m.subagents = subagents;
                m.by_hand = by_hand;
                m.profile = profile;
                // Owned: the link names the old one by its id.
                m.carries_on = Some(id.to_string());
            })?;
            (meta, title)
        };
        let note = note(&title, brief);
        self.inner.emit_conversations();
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call; the brief kept for the draft should the note fail.
        let (new, kept) = (meta.id.clone(), brief.to_string());
        self.inner.rt.spawn(async move {
            let pushed = match inner.chat(&new).await {
                Some(chat) => chat
                    .mem
                    .push(vec![NewMsg::new(Kind::Note, note)])
                    .map_err(|e| e.to_string()),
                None => Err("no memory".into()),
            };
            match pushed {
                Ok(roots) => inner.emit(EngineEvent::Logged { id: new, roots }),
                Err(e) => {
                    // The user's brief is never lost: in the new conversation's draft, to send,
                    // by the drafts' own path (each interface merges it with its field).
                    tracing::error!("conversation {new}: a fresh start's note: {e}");
                    inner.save_draft(NOTE_WRITER, &new, kept);
                }
            }
        });
        Some(meta)
    }
}
