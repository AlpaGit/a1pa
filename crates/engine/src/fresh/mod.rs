//! Starting fresh with the key points: a new conversation that carries on from another, opened by
//! a brief of what matters for what comes next (decisions and their reasons, the user's rules,
//! the facts and where things stand, what is left to do, the files in play). The brief is written
//! by the conversation's model from what it holds, as a side question is (docs/MEMORY.md §8 bis:
//! a hidden branch at its end, no tool, nothing logged), then shown to the user, who may change
//! it before anything is made. The new conversation opens with a `note` (the kind imports open
//! with), takes the old one's folders, model and account, mode and Smart-Compact, and names the
//! conversation it carries on from (`Meta::carries_on`); the old one is left as it is.

pub mod said;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::chat::HEAD;
use crate::conversations::Meta;
use crate::side::SideFailure;
use crate::{Engine, EngineEvent, Inner};

/// What the model is asked, in English, the only place it is written.
pub const BRIEF: &str = concat!(
    "The user wants to start a fresh conversation that carries on from this one. Write the brief ",
    "that will open it: only what the next conversation needs, drawn from everything above. Keep, ",
    "in this order, under short headings: the decisions taken, each with its reason; the rules and ",
    "preferences the user gave; the facts established and where things stand now; what is left to ",
    "do and the open questions, with any TEMP: marks named in the conversation; the files and ",
    "folders in play, by their paths. Leave out what no longer matters: ideas dropped, back and ",
    "forth, greetings. Write it for the agent that will read it, in the language of the ",
    "conversation, in about 4000 characters at most. Answer with the brief alone, no preamble. ",
    crate::words::plain_writing!()
);

/// How often the brief being written is told (AGENTS.md §3, "Streaming").
const PACE: std::time::Duration = std::time::Duration::from_millis(50);

/// A brief's bytes at most: a model that writes more is cut at the end of a line within it.
pub const MAX: usize = 8 * 1024;

/// The note that opens the new conversation, for the model: where it comes from, then the brief.
pub fn note(title: &str, brief: &str) -> String {
    let title = match title.trim() {
        "" => "an untitled conversation",
        t => t,
    };
    // Built once, as the new conversation opens.
    format!(
        "Key points of \"{title}\", the conversation this one carries on from:\n\n{}",
        brief.trim()
    )
}

/// What a brief being written tells the front ends.
// Cloned: an event goes to each front end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BriefUpdate {
    /// The brief as far as it came (whole words); empty when a new attempt starts over.
    Text(String),
    /// The brief, whole (cut to `MAX`).
    Done(String),
    /// No brief: why (none when the user stopped it).
    Failed(Option<SideFailure>),
}

/// The briefs being written, by conversation, with what stops each.
#[derive(Default)]
pub struct Briefs {
    running: Mutex<HashMap<String, (u64, CancellationToken)>>,
    next: Mutex<u64>,
}

impl Briefs {
    /// A brief starts for `id`: the one before it stops (asked again).
    fn start(&self, id: &str) -> (u64, CancellationToken) {
        let n = {
            let mut next = self.next.lock();
            *next += 1;
            *next
        };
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

    /// Brief `n` of `id` ended: whether it was still the one asked (not replaced).
    fn end(&self, id: &str, n: u64) -> bool {
        let mut running = self.running.lock();
        let current = running.get(id).is_some_and(|(m, _)| *m == n);
        if current {
            running.remove(id);
        }
        current
    }

    fn stop(&self, id: &str) {
        if let Some((_, stop)) = self.running.lock().remove(id) {
            stop.cancel();
        }
    }
}

/// `text` cut to `MAX` bytes at the end of a line (a model that wrote more than asked).
pub fn bounded(text: &str) -> &str {
    let text = text.trim();
    if text.len() <= MAX {
        return text;
    }
    let mut end = MAX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    match text[..end].rfind('\n') {
        Some(line) => text[..line].trim_end(),
        None => &text[..end],
    }
}

/// The conversation that carries on from `id` (the latest, out of the trash), for the old one's
/// link.
pub fn next_of<'a>(list: &'a [Meta], id: &str) -> Option<&'a Meta> {
    list.iter()
        .filter(|m| m.carries_on.as_deref() == Some(id) && m.trashed.is_none())
        .max_by_key(|m| m.created)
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
    /// (`EngineEvent::Brief`); asked again, the one before it stops.
    pub fn fresh_brief(&self, id: &str) {
        let (n, stop) = self.inner.briefs.start(id);
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call.
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            // Allocated: the call's messages, once per brief.
            let turn = format!("{HEAD}{BRIEF}");
            let told = Mutex::new(None::<std::time::Instant>);
            let send = |said: Option<&str>| {
                let Some(text) = said else {
                    // A new attempt starts over: what the failed one wrote goes.
                    tell(&inner, &id, BriefUpdate::Text(String::new()));
                    return;
                };
                let mut last = told.lock();
                if last.is_some_and(|t| t.elapsed() < PACE) {
                    return;
                }
                *last = Some(std::time::Instant::now());
                let ready = &text[..crate::stream::ready_len(text)];
                // Allocated: the event owns the words so far.
                tell(&inner, &id, BriefUpdate::Text(ready.to_string()));
            };
            let written = crate::side::aside(&inner, &id, turn, &|_| {}, &send);
            let answer = tokio::select! {
                a = written => Some(a),
                _ = stop.cancelled() => None,
            };
            // Replaced by another brief of the same conversation: that one tells.
            if !inner.briefs.end(&id, n) && answer.is_some() {
                return;
            }
            let update = match answer {
                Some(Ok(text)) if !text.trim().is_empty() => {
                    // Allocated: the brief, kept by the front end that shows it.
                    BriefUpdate::Done(bounded(&text).to_string())
                }
                Some(Ok(_)) => BriefUpdate::Failed(Some(SideFailure::Down)),
                Some(Err(why)) => BriefUpdate::Failed(Some(why)),
                None => BriefUpdate::Failed(None),
            };
            tell(&inner, &id, update);
        });
    }

    /// Stops the brief being written for `id`.
    pub fn fresh_stop(&self, id: &str) {
        self.inner.briefs.stop(id);
    }

    /// A new conversation that carries on from `id`, opened by `brief` in a note: the old one's
    /// folders, model and account, mode, Smart-Compact and the agent's profile, and its link to
    /// it. The old one is left as it is. None: no such conversation, or an empty brief.
    pub fn fresh_start(&self, id: &str, brief: String) -> Option<Meta> {
        let brief = brief.trim();
        if brief.is_empty() {
            return None;
        }
        let (meta, title) = {
            let mut convs = self.inner.convs.lock();
            let old = convs.get(id).filter(|m| m.trashed.is_none())?;
            // Copied: the new conversation takes these from the old one (a few short values),
            // and its note names the old one by its title.
            let (pick, folders, title) = (old.pick.clone(), old.folders.clone(), old.title.clone());
            let (mode, on, review, answers) =
                (old.mode, old.smart.on, old.review, old.auto_answers);
            // Copied: the profile holds where it was chosen, its connector with it.
            let profile = old.profile.clone();
            let made = convs.create(pick, None, String::new(), folders);
            let meta = convs.update(&made.id, |m| {
                m.mode = mode;
                m.smart.on = on;
                m.review = review;
                m.auto_answers = answers;
                m.profile = profile;
                // Owned: the link names the old one by its id.
                m.carries_on = Some(id.to_string());
            })?;
            (meta, title)
        };
        let note = note(&title, brief);
        self.inner.emit_conversations();
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call.
        let new = meta.id.clone();
        self.inner.rt.spawn(async move {
            let Some(chat) = inner.chat(&new).await else {
                tracing::error!("conversation {new}: a fresh start's note found no memory");
                return;
            };
            match chat.mem.push(vec![NewMsg::new(Kind::Note, note)]) {
                Ok(roots) => inner.emit(EngineEvent::Logged { id: new, roots }),
                Err(e) => tracing::error!("conversation {new}: a fresh start's note: {e}"),
            }
        });
        Some(meta)
    }
}
