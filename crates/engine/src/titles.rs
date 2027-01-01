//! Titles written by a quick model (`writer_picks`): once the first exchange of a conversation is
//! done, a conversation still named by its first line gets a short title, once per run; the
//! palette's "Regenerate the title" asks again whenever the user wants. A title the user gave is
//! never replaced on its own: one renamed meanwhile keeps its name. Without a connector that
//! answers, the first line stays. Like a commit message, it is no turn and nothing is logged.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use alpaa_core::Kind;

use crate::commit_msg::call;
use crate::context::{Call, Part, Spread, Weighed};
use crate::conversations::title_from;
use crate::{Engine, Inner};

/// The instructions of every title call.
pub const SYSTEM: &str = concat!(
    "You name a conversation from its first exchange. The title has at most six words, in the \
     language the user wrote in, no quotes, no final period. ",
    crate::words::plain_writing!(),
    " Put it between <title> and </title>, and write nothing outside them."
);

/// Bytes of each message the model reads at most.
const MESSAGE_BUDGET: usize = 2_000;

/// The conversations titled (or tried) in this run: a title is asked once on its own.
fn tried() -> &'static Mutex<HashSet<String>> {
    static TRIED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    TRIED.get_or_init(Default::default)
}

impl Engine {
    /// A turn of `id` ended: if it is still named by its first message's first line, a quick
    /// model gives it a short title (once per run).
    pub fn title_after_turn(&self, id: &str) {
        // Its look reads the conversation: on the engine's runtime, never the caller's thread.
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.inner
            .rt
            .spawn(async move { title_if_first_line(&inner, &id) });
    }

    /// The palette's "Regenerate the title": a new title from a quick model, in place of the one
    /// it has now (unless renamed meanwhile). Answers how it went, for the interface to say.
    pub fn regenerate_title(&self, id: &str) -> impl Future<Output = Retitled> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Owned for the engine's task: a share of its state and the conversation's id.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            // The title it has now, to tell a rename made meanwhile (a short string).
            let was = inner.convs.lock().get(&id).map(|m| m.title.clone());
            let said = match (was, first_exchange(&inner, &id)) {
                (Some(was), Some((user, reply))) => {
                    match retitle(&inner, &id, &was, &user, &reply).await {
                        Some(title) => Retitled::Titled(title),
                        None => Retitled::NoModel,
                    }
                }
                _ => Retitled::NoExchange,
            };
            let _ = tx.send(said);
        });
        // The runtime gone before it answered: no model wrote one.
        async move { rx.await.unwrap_or(Retitled::NoModel) }
    }
}

/// How a title asked again went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retitled {
    /// The new title (it went in, unless the conversation was renamed meanwhile).
    Titled(String),
    /// No exchange to name yet: a message and its reply.
    NoExchange,
    /// No model could write one (none set up, or none answered).
    NoModel,
}

/// A conversation still named by its first message's first line gets a short title, once.
fn title_if_first_line(inner: &Arc<Inner>, id: &str) {
    let Some(meta) = inner.convs.lock().get(id).cloned() else {
        return;
    };
    // An imported conversation keeps its source's title; a branch, its parent's.
    if meta.src.is_some() || meta.parent.is_some() || meta.trashed.is_some() {
        return;
    }
    let Some((user, reply)) = first_exchange(inner, id) else {
        return;
    };
    // One the user or an agent gave stays, even the first line's own words.
    if meta.titled.is_some() || meta.title != title_from(&user) {
        return;
    }
    let fresh = tried().lock().is_ok_and(|mut t| t.insert(id.to_string()));
    if fresh {
        write_title(inner, id, meta.title, user, reply);
    }
}

fn write_title(inner: &Arc<Inner>, id: &str, was: String, user: String, reply: String) {
    // Owned for the task: a share of the engine's state and the conversation's id.
    let (inner, id) = (Arc::clone(inner), id.to_string());
    inner.rt.clone().spawn(async move {
        retitle(&inner, &id, &was, &user, &reply).await;
    });
}

/// Asks the writer models in turn (`writer_picks`) for a title of the exchange, and puts the
/// first one in (unless renamed meanwhile); the title, or None if none answered.
async fn retitle(
    inner: &Arc<Inner>,
    id: &str,
    was: &str,
    user: &str,
    reply: &str,
) -> Option<String> {
    let (request, exchange) = request(user, reply);
    // Where its context goes: the instructions, the exchange, the words that ask for the title.
    let mut spread = Spread::of(Call::Title, 0);
    spread.add(Part::System, SYSTEM.len());
    spread.add(Part::Messages, exchange);
    spread.add(Part::Task, request.len() - exchange);
    for pick in inner.writer_picks(Some(id), None) {
        // Cloned: each try's spread is its own (a few numbers).
        let weighed = Some(Weighed {
            id,
            spread: spread.clone(),
        });
        let asked = call(
            inner,
            &pick,
            SYSTEM,
            &request,
            false,
            Some(id),
            weighed,
            &|_| {},
        );
        if let Ok(answer) = asked.await {
            let title = clean(&answer);
            if title.is_empty() {
                continue;
            }
            // The list takes one copy; the interface says the other.
            set_if_unchanged(inner, id, was, title.clone());
            return Some(title);
        }
    }
    None
}

/// The title goes in, unless the conversation was renamed while it was written.
fn set_if_unchanged(inner: &Arc<Inner>, id: &str, was: &str, title: String) {
    let kept = |m: &crate::conversations::Meta| m.title == was;
    if inner.convs.lock().get(id).is_some_and(kept) {
        inner.retitle(&[id], &title, None);
        inner.emit_conversations();
    }
}

/// The first message of the user and the first reply after it, if both are there.
fn first_exchange(inner: &Inner, id: &str) -> Option<(String, String)> {
    let (user, reply) = opening(inner, id)?;
    Some((user, reply?))
}

/// The first message of the user, and the first reply after it, if there.
pub(crate) fn opening(inner: &Inner, id: &str) -> Option<(String, Option<String>)> {
    let chat = inner.chats.lock().get(id).cloned()?;
    let count = chat.mem.count();
    let mut user: Option<String> = None;
    for i in 0..count.min(64) {
        let root = chat.mem.message(i)?;
        match (root.kind, &user) {
            (Kind::User, None) => user = Some(root.text),
            (Kind::Agent, Some(_)) => return Some((user?, Some(root.text))),
            _ => {}
        }
    }
    Some((user?, None))
}

/// What the model reads: the first exchange, each message cut to a budget, then the words that
/// ask for the title; and the exchange's bytes, the request's first ones.
fn request(user: &str, reply: &str) -> (String, usize) {
    use crate::commit_msg::cut;
    let mut text = format!(
        "<user>\n{}\n</user>\n<assistant>\n{}\n</assistant>\n\n",
        cut(user, MESSAGE_BUDGET, 0),
        cut(reply, MESSAGE_BUDGET, 0)
    );
    let exchange = text.len();
    text.push_str("Name this conversation, between <title> and </title>.");
    (text, exchange)
}

/// A title as it goes in the list: what is between `<title>` and `</title>` (all of the answer
/// if it used no tag), one line, no quotes, no final period, 80 characters at most.
pub(crate) fn clean(answer: &str) -> String {
    let answer = match answer.find("<title>") {
        Some(k) => {
            let rest = &answer[k + "<title>".len()..];
            rest.split("</title>").next().unwrap_or(rest)
        }
        None => answer,
    };
    let line = answer
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    of_line(line)
}

/// A line as a title goes in the list: no quotes around it, no final period, 80 characters at
/// most.
pub(crate) fn of_line(line: &str) -> String {
    let line = line
        .trim_matches(|c| matches!(c, '"' | '\'' | '«' | '»' | '“' | '”' | '*' | '#'))
        .trim();
    let line = line.strip_suffix('.').unwrap_or(line).trim();
    let cut: String = line.chars().take(80).collect();
    // Owned: cut on a space, it ends with none.
    cut.trim_end().to_string()
}

#[cfg(test)]
mod tests;
