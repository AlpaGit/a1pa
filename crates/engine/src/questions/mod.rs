//! The questions an agent asks the user, with choices, and their answers (one system for a CLI's
//! own questions, a1pa's `ask` tool, and what a list of points asks the user): kept with the
//! conversation (`Meta::questions`, nothing written while none) until they are answered, then as
//! quiet lines until the user writes, so they outlive a restart and a change of host, and travel
//! with the list to every front end.
//!
//! - a1pa's `ask` never holds the call: it answers at once, each question's answer when the Auto
//!   mode took it, else what the agent does meanwhile. The user's answers go later, together,
//!   as one message of theirs, logged as it is, once no question waits any more: it opens the
//!   next turn, or steers the one at work, taken at its next admission as a message sent now.
//! - A CLI's own questions hold its call: answered, their answers go back to it (`Waiters`). A
//!   call that ends first leaves them with the conversation; their answers then go as the
//!   user's message.
//! - The Auto mode (the settings' `auto_answers`, and each conversation's choice, which wins)
//!   gives a question that carries a recommended choice that choice at once; the user can still
//!   change it, and the new answer goes as their message. It never answers an approval.
//! - What the agent says it does next shows as a chip: one click sends "go on" as the user's
//!   message. Anything the user writes takes its place.

pub mod always;
pub mod prompt;
pub mod said;
mod tell;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

use alpaa_core::{Answer, BoxFuture, Question, Questions};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::conversations::{Meta, Out, now_ms};
use crate::{Engine, Inner};

/// A question as it waits with its conversation, and its answer so far. Cloned with the meta it
/// is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub question: Question,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Taken>,
    /// The answer taken on its own that the agent was told before the user changed it, as it
    /// read it: the new answer says it replaces that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// An answer given. Cloned with the question it answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub answer: Answer,
    /// Taken on its own by the Auto mode: the recommended choice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// The agent knows it already (the tool's answer said it, the CLI's call took it): it goes
    /// in no message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
}

/// Questions asked together: one call of `ask`, one request of a CLI's own tool. Cloned with
/// the meta it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Set {
    /// Its number in the conversation: what the front ends answer it by. Never given twice in a
    /// conversation (the seconds of its asking, or one more than the last), so an answer that
    /// comes late never lands on another question.
    pub n: u32,
    /// Asked by a CLI's own tool: its call waits on the answers while it runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cli: bool,
    /// Asked by a CLI's own tool, its call waiting or not any more: nothing told its agent to go
    /// on meanwhile (`said::meanwhile`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_cli: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Asked>,
    /// What the agent said it does next: a chip starts it in one click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// Asked by another conversation's agent about an item of a work list this conversation
    /// coordinates (`worklists`): its answers go back to that conversation, never to this one.
    /// Not written for a conversation's own questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Asker>,
}

/// Who asked a set of questions shown in a work list's coordinator: the conversation its answers
/// go to, its list and item. Written as `[chat, list, item]`. Cloned with the set it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    from = "(String, String, Option<u32>)",
    into = "(String, String, Option<u32>)"
)]
pub struct Asker {
    pub chat: String,
    pub list: String,
    pub item: Option<u32>,
}

impl From<(String, String, Option<u32>)> for Asker {
    fn from((chat, list, item): (String, String, Option<u32>)) -> Asker {
        Asker { chat, list, item }
    }
}

impl From<Asker> for (String, String, Option<u32>) {
    fn from(a: Asker) -> (String, String, Option<u32>) {
        (a.chat, a.list, a.item)
    }
}

impl Set {
    /// Its questions that wait for the user's answer.
    pub fn open(&self) -> usize {
        self.questions.iter().filter(|q| q.answer.is_none()).count()
    }
}

/// How many questions of `sets` wait for the user's answer.
pub fn open(sets: &[Set]) -> usize {
    sets.iter().map(Set::open).sum()
}

/// Whether conversation `m` waits for the user's answer to a question its agent waits on before
/// it acts (a question that blocks): its line in the list says it waits, as an approval does.
pub fn waits_for_user(m: &Meta) -> bool {
    m.questions
        .iter()
        .flat_map(|s| &s.questions)
        .any(|q| q.answer.is_none() && q.question.blocks)
}

/// Whether conversation `m` has a question waiting for the user's answer, whether its agent
/// waits on it or went on meanwhile: a decision only the user makes, worth a notification
/// (`notify`). Its line in the list says it waits only for a question that blocks.
pub fn asks_user(m: &Meta) -> bool {
    open(&m.questions) > 0
}

/// Whether `sets` still hold something for someone: a question waiting for the user's answer, or
/// an answer its agent (here, or another conversation's) was not told yet. Answers told stay
/// only as quiet lines until the user writes: they hold nothing.
pub fn pending(sets: &[Set]) -> bool {
    sets.iter()
        .flat_map(|s| &s.questions)
        .any(|q| q.answer.as_ref().is_none_or(|t| !t.told))
}

/// Whether "Always" is offered on question `q` of conversation `m`: answered, in a conversation
/// tied to a folder (where the rule goes), and not a secret.
pub fn always_offered(m: &Meta, q: &Asked) -> bool {
    always_offered_in(!m.folders.is_empty(), q)
}

/// `always_offered`, for a conversation tied to a folder or not (`folders`).
pub fn always_offered_in(folders: bool, q: &Asked) -> bool {
    q.answer.is_some() && !q.question.secret && folders
}

/// The questions as this version reads them: a set of another shape is left out (logged), and
/// the rest of the meta still reads.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Set>, D::Error> {
    let serde_json::Value::Array(list) = serde_json::Value::deserialize(d)? else {
        tracing::warn!("the questions of a conversation do not read: no list");
        return Ok(Vec::new());
    };
    // Owned: the meta keeps them.
    Ok(list
        .into_iter()
        .filter_map(|v| match serde_json::from_value::<Set>(v) {
            Ok(s) => Some(s),
            Err(e) => {
                tracing::warn!("questions of a conversation do not read: {e}");
                None
            }
        })
        .collect())
}

/// A set of questions a call waits on: its conversation, and its number there.
type Waiting = (String, u32);

/// The CLIs' calls that wait on their questions, by conversation and set: where the answers go.
#[derive(Default)]
pub(crate) struct Waiters(Mutex<HashMap<Waiting, oneshot::Sender<Vec<Answer>>>>);

impl Waiters {
    fn waits(&self, id: &str, n: u32) -> bool {
        let waiters = self.0.lock();
        // Zero allocation: only active CLI question prompts live here (0 to a couple of entries).
        waiters.keys().any(|(k, m)| *m == n && k == id)
    }
}

/// Whether set `s` was asked by another conversation, is answered whole, and still has answers
/// not yet told to its asker.
fn asked_from_ready(s: &Set) -> bool {
    s.from.is_some()
        && s.open() == 0
        && s.questions
            .iter()
            .any(|q| q.answer.as_ref().is_some_and(|t| !t.told))
}

/// Lets a set go from the waiters when its call stops waiting, answered or not: the set stays
/// with the conversation, its answers then going as a message.
struct Unwait {
    inner: Weak<Inner>,
    key: Waiting,
}

impl Drop for Unwait {
    fn drop(&mut self) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let waited = inner.questions.0.lock().remove(&self.key).is_some();
        // The engine leaving keeps them as they are: the next one finds the turn they cut.
        if !waited || inner.leaving() {
            return;
        }
        // Its call ended unanswered (a Stop, a cut): no call waits on these questions any more,
        // and what the user answers goes as a message.
        let (id, n) = (&self.key.0, self.key.1);
        let mut open = false;
        inner.convs.lock().update(id, |m| {
            if let Some(s) = m.questions.iter_mut().find(|s| s.n == n) {
                s.cli = false;
                for q in &mut s.questions {
                    q.question.blocks = false;
                }
                open = true;
            }
        });
        if open {
            inner.settle(id);
        }
    }
}

/// The answers `sets` hold now, for the questions of set `n`, in their order (None: not
/// answered).
fn answers_of(sets: &[Set], n: u32) -> Vec<Option<Answer>> {
    sets.iter()
        .find(|s| s.n == n)
        .map(|s| {
            // Cloned: the answers travel to the agent, the meta keeps its own.
            s.questions
                .iter()
                .map(|q| q.answer.as_ref().map(|t| t.answer.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// `answer`, the user's, to `q`. The same as the one the agent was told before a "Change": the
/// agent knows it already, and nothing goes.
fn take(q: &mut Asked, answer: Answer) {
    let same = q
        .was
        .as_deref()
        .is_some_and(|was| was == answer.words(&q.question));
    if same {
        q.was = None;
    }
    q.answer = Some(Taken {
        answer,
        auto: false,
        told: same,
    });
}

/// The recommended answer of `q`, if it carries one.
fn recommended(q: &Question) -> Option<Answer> {
    let picked = q.recommended();
    (!picked.is_empty()).then_some(Answer::Picked(picked))
}

impl Inner {
    /// Whether conversation `id`'s agent's questions take their recommended choice on their own:
    /// the conversation's choice, else the settings'.
    pub(crate) fn auto_answers(&self, id: &str) -> bool {
        let chosen = self.convs.lock().get(id).and_then(|m| m.auto_answers);
        chosen.unwrap_or_else(|| self.config.read().auto_answers())
    }

    /// Conversation `id`'s agent asks `questions` (`cli`: by a CLI's own tool, whose call waits),
    /// and says it does `next` after: the set's number and the answers known now, those the Auto
    /// mode took (None: the conversation is gone).
    pub(crate) fn ask(
        &self,
        id: &str,
        questions: Vec<Question>,
        next: Option<String>,
        cli: bool,
    ) -> Option<(u32, Vec<Option<Answer>>)> {
        self.ask_set(id, questions, next, cli, None)
    }

    /// Questions about an item of a work list, shown in conversation `id` (its coordinator) for
    /// the conversation `from` names, where their answers go (`worklists`). As `ask` otherwise.
    pub(crate) fn ask_from(
        &self,
        id: &str,
        questions: Vec<Question>,
        from: Option<Asker>,
    ) -> Option<(u32, Vec<Option<Answer>>)> {
        self.ask_set(id, questions, None, false, from)
    }

    fn ask_set(
        &self,
        id: &str,
        questions: Vec<Question>,
        next: Option<String>,
        cli: bool,
        from: Option<Asker>,
    ) -> Option<(u32, Vec<Option<Answer>>)> {
        let auto = self.auto_answers(id);
        // Allocated: each question with its answer so far, kept in the meta.
        let asked: Vec<Asked> = questions
            .into_iter()
            .map(|question| {
                let answer = recommended(&question).filter(|_| auto).map(|answer| Taken {
                    answer,
                    auto: true,
                    // The tool's answer tells it; a CLI's call takes it with the rest.
                    told: !cli,
                });
                Asked {
                    question,
                    answer,
                    was: None,
                }
            })
            .collect();
        let mut out = None;
        // INVARIANT: the seconds since 1970 fit a u32 until 2106.
        let secs = u32::try_from(now_ms() / 1000).unwrap_or(u32::MAX - 1);
        self.convs.lock().update(id, |m| {
            let last = m.questions.iter().map(|s| s.n).max().unwrap_or(0);
            let n = secs.max(last + 1);
            m.questions.push(Set {
                n,
                cli,
                from_cli: cli,
                questions: asked,
                next,
                from,
            });
            out = Some((n, answers_of(&m.questions, n)));
        });
        out
    }

    /// The `ask` tool, called by conversation `id`'s agent: what it answers.
    pub(crate) fn ask_tool(self: &Arc<Self>, id: &str, input: &serde_json::Value) -> String {
        let (questions, next) = match prompt::read(input) {
            Ok(asked) => asked,
            Err(how) => return how.to_string(),
        };
        let has_next = next.is_some();
        // Cloned: the answer names the questions the meta now keeps.
        let Some((_, known)) = self.ask(id, questions.clone(), next, false) else {
            return prompt::NO_CHAT.to_string();
        };
        self.emit_conversations();
        prompt::answer(&questions, &known, has_next)
    }

    /// A CLI's own questions in conversation `id`: its call waits on their answers, however long
    /// they take (those the Auto mode takes, at once). Dropped first, the questions stay, their
    /// answers going as the user's message.
    pub(crate) fn ask_cli(
        self: &Arc<Self>,
        id: &str,
        asked: Questions,
    ) -> BoxFuture<'static, Option<Vec<Answer>>> {
        let Some((n, known)) = self.ask(id, asked.questions, None, true) else {
            return Box::pin(async { None });
        };
        let (tx, rx) = oneshot::channel();
        // Owned: the key names the conversation while the call waits.
        let key = (id.to_string(), n);
        // Waited on before any front end hears of it: an answer that comes at once finds the
        // call.
        self.questions.0.lock().insert(key.clone(), tx);
        self.emit_conversations();
        let unwait = Unwait {
            inner: Arc::downgrade(self),
            key,
        };
        // Answered already (all on their own): the call takes them at once.
        if known.iter().all(Option::is_some) {
            self.settle(id);
        }
        Box::pin(async move {
            let _unwait = unwait;
            rx.await.ok()
        })
    }

    /// The questions of conversation `id` as answered now: a CLI's set fully answered goes back
    /// to its call while it waits; then each other set fully answered sends the answers the
    /// agent was not told, all together as the user's message, and stays as quiet lines until
    /// the user writes.
    /// During a turn they steer it: the running call takes them at its next admission, as a
    /// message sent now (`offer_answers`); one that takes no message mid-turn leaves them to the
    /// turn's end (`release_queue`), and a Stop before their admission leaves them to the user,
    /// as anything no model received.
    pub(crate) fn settle(self: &Arc<Self>, id: &str) {
        self.to_calls(id);
        // Those another conversation's agent asked go back to it, whatever this one does.
        self.settle_asked_from(id);
        if self.at_work(id) {
            self.offer_answers(id);
            self.emit_conversations();
            return;
        }
        let mut message = None;
        {
            let mut convs = self.convs.lock();
            // Read first: a set partly answered writes nothing.
            if convs.get(id).is_some_and(|m| self.answers_ready(id, m)) {
                convs.update(id, |m| message = self.tell_answers(id, m));
            }
        }
        self.emit_conversations();
        if let Some(text) = message {
            // The user answered: reports held after a Stop flow again, as after any message.
            self.subchats.unhold(id);
            self.send_or_queue(id, Out::text(text), None, Vec::new(), Vec::new());
        }
    }

    /// Whether `settle(id)` has any answered set to hand to a waiting call, send back to another
    /// conversation, or tell to this conversation's agent. Checked under the list's lock so
    /// opening an idle conversation with open or already-told questions writes and emits nothing.
    pub(crate) fn questions_need_settle(&self, id: &str, m: &Meta) -> bool {
        m.questions.iter().any(|s| {
            (s.cli && s.open() == 0 && self.questions.waits(id, s.n)) || asked_from_ready(s)
        }) || self.answers_ready(id, m)
    }

    /// The sets of conversation `id` that another conversation's agent asked (a work list's item,
    /// `Set::from`), answered whole: their answers go to that conversation as the user's message,
    /// and to the item's journal; they stay here as quiet lines until the user writes here.
    fn settle_asked_from(self: &Arc<Self>, id: &str) {
        // Allocated: per set answered, where it goes, its message and its answers' words (a few).
        let mut out: Vec<(Asker, u32, String, Vec<String>)> = Vec::new();
        {
            let mut convs = self.convs.lock();
            // Read first: sets without `from`, partly answered, or already told write nothing.
            if convs
                .get(id)
                .is_some_and(|m| m.questions.iter().any(asked_from_ready))
            {
                convs.update(id, |m| {
                    for s in m.questions.iter_mut().filter(|s| asked_from_ready(s)) {
                        // Cloned: asker metadata travels past the conversations lock to send answers.
                        let Some(from) = s.from.clone() else {
                            continue;
                        };
                        // Borrowed: the message is made from the questions before they are marked told.
                        let untold: Vec<(&Question, &Answer, Option<&str>)> = s
                            .questions
                            .iter()
                            .filter_map(|q| {
                                let t = q.answer.as_ref().filter(|t| !t.told)?;
                                let was = q.was.as_deref().filter(|_| !q.question.secret);
                                Some((&q.question, &t.answer, was))
                            })
                            .collect();
                        let message = prompt::message(&untold);
                        // The item's journal keeps each answer's words (never a secret's).
                        let words = untold
                            .iter()
                            .map(|(q, a, _)| match q.secret {
                                true => prompt::SECRET.to_string(),
                                false => a.words(q),
                            })
                            .collect();
                        out.push((from, s.n, message, words));
                        for q in &mut s.questions {
                            q.was = None;
                            if let Some(t) = q.answer.as_mut() {
                                t.told = true;
                            }
                        }
                    }
                });
            }
        }
        for (from, n, text, words) in out {
            self.worklist_answered(&from, n, &words);
            // The user answered: what reached the asker after a Stop flows again.
            self.subchats.unhold(&from.chat);
            // As a message sent now: the asker's turn at work takes them at its next admission
            // (in its queue until then); at rest, they open its next turn. Decided under the
            // queue's locks, so a turn starting meanwhile still takes them.
            self.send_pending(&from.chat, Out::text(text), None, Vec::new());
        }
    }

    /// The CLIs' sets of conversation `id` answered whole go to their calls that wait on them.
    /// Told so, a set stays as its quiet lines (one taken on its own can still change) until the
    /// user writes; a call that stopped waiting at that very moment leaves them untold, to go by
    /// message.
    fn to_calls(&self, id: &str) {
        let mut answered: Vec<(u32, Vec<Answer>)> = Vec::new();
        {
            let convs = self.convs.lock();
            let Some(m) = convs.get(id) else {
                return;
            };
            for s in &m.questions {
                if s.cli && s.open() == 0 && self.questions.waits(id, s.n) {
                    // Cloned: the call takes them, the record keeps its own until it goes.
                    let answers = s
                        .questions
                        .iter()
                        .filter_map(|q| q.answer.as_ref().map(|t| t.answer.clone()))
                        .collect();
                    answered.push((s.n, answers));
                }
            }
        }
        for (n, answers) in answered {
            // Told before they go: the call may end on them at once, and its turn's end must
            // not find them untold with no call waiting, and send them again by message.
            let told = |convs: &mut crate::conversations::Conversations, told: bool| {
                convs.update(id, |m| {
                    if let Some(s) = m.questions.iter_mut().find(|s| s.n == n) {
                        for q in &mut s.questions {
                            // Words of the user's own to a question that takes only its choices
                            // did not go to the call: they go as the user's message (`settle`).
                            let kept_back = q.question.closed
                                && matches!(
                                    q.answer.as_ref().map(|t| &t.answer),
                                    Some(Answer::Own(_))
                                );
                            if let Some(t) = q.answer.as_mut() {
                                t.told = told && !kept_back;
                            }
                        }
                    }
                });
            };
            let tx = {
                let mut convs = self.convs.lock();
                // Taken from the waiters and told in one hold of the list's lock: an admission
                // of the answers (`tell_answers`) never finds them in between, untold with no
                // call waiting, to send them again by message.
                // Owned: the key names the conversation.
                let Some(tx) = self.questions.0.lock().remove(&(id.to_string(), n)) else {
                    continue;
                };
                told(&mut convs, true);
                tx
            };
            // The call stopped waiting at that very moment: untold, they go by message.
            if tx.send(answers).is_err() {
                told(&mut self.convs.lock(), false);
            }
        }
    }

    /// A message `text` was logged in conversation `id`. One the user wrote takes the place of
    /// the next step's chip and of the questions they left untouched that no call waits on (the
    /// agent reads the message instead), and the answers it knows stop showing. The answers
    /// message a1pa made changes nothing; the "Continue" one only takes the chip.
    pub(crate) fn questions_user_wrote(&self, id: &str, text: &str) {
        let made = said::read(alpaa_core::Kind::User, text);
        // The answers' message: the agent goes on from them, its next step's chip goes.
        if matches!(made, Some(said::Said::Answers(_))) {
            let mut changed = false;
            self.convs.lock().update(id, |m| {
                for s in &mut m.questions {
                    changed |= s.next.take().is_some();
                }
            });
            if changed {
                self.emit_conversations();
            }
            return;
        }
        let mut changed = false;
        self.convs.lock().update(id, |m| {
            let before = m.questions.len();
            for s in &mut m.questions {
                changed |= s.next.take().is_some();
            }
            if made.is_none() {
                m.questions.retain(|s| {
                    // An answer taken on its own is no answer of the user's.
                    let untouched = s
                        .questions
                        .iter()
                        .all(|q| q.answer.as_ref().is_none_or(|t| t.auto));
                    let waited = s.cli && self.questions.waits(id, s.n);
                    let unknown = s
                        .questions
                        .iter()
                        .any(|q| q.answer.as_ref().is_none_or(|t| !t.told));
                    // Another conversation's agent asked it: a message written here is no
                    // answer of its.
                    unknown && (waited || !untouched || s.from.is_some())
                });
            }
            changed |= m.questions.len() != before;
        });
        if changed {
            self.emit_conversations();
        }
    }

    /// A message `out` sent while a CLI's call waits on its questions in conversation `id`
    /// answers them, as the user's own words: the call goes on with it (the message is not sent
    /// on its own). Never a secret's (the message would be taken for the secret) nor one that
    /// takes only its choices (the words would wait for the turn's end): the message goes on its
    /// own then. False: no call waits, the message carries files, or no question takes it.
    pub(crate) fn answer_by_message(self: &Arc<Self>, id: &str, out: &Out) -> bool {
        let words = out.text.trim();
        if words.is_empty() || !out.files.is_empty() {
            return false;
        }
        let mut any = false;
        self.convs.lock().update(id, |m| {
            for s in m
                .questions
                .iter_mut()
                .filter(|s| s.cli && self.questions.waits(id, s.n))
            {
                for q in s
                    .questions
                    .iter_mut()
                    .filter(|q| q.answer.is_none() && !q.question.secret && !q.question.closed)
                {
                    q.answer = Some(Taken {
                        // Owned: the answer keeps the user's words.
                        answer: Answer::Own(words.to_string()),
                        auto: false,
                        told: false,
                    });
                    any = true;
                }
            }
        });
        if any {
            self.settle(id);
        }
        any
    }

    /// Whether conversation `id` holds a CLI's questions not answered: a turn a restart cut while
    /// they waited does not go on by itself, their answers open the next one.
    pub(crate) fn cli_questions_open(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.questions.iter().any(|s| s.cli && s.open() > 0))
    }

    /// Changes question `k` of set `n` of conversation `id` with `f`, then settles: whether it
    /// was there.
    fn edit_question(
        self: &Arc<Self>,
        id: &str,
        n: u32,
        k: usize,
        f: impl FnOnce(&mut Asked),
    ) -> bool {
        let mut found = false;
        self.convs.lock().update(id, |m| {
            if let Some(q) = m
                .questions
                .iter_mut()
                .find(|s| s.n == n)
                .and_then(|s| s.questions.get_mut(k))
            {
                f(q);
                found = true;
            }
        });
        if found {
            self.settle(id);
        }
        found
    }
}

impl Engine {
    /// The user's answer to question `k` of set `n` of conversation `id` (a choice, several, or
    /// their own words). An answer the question does not take, or one for a question gone
    /// (answered elsewhere and sent), does nothing.
    pub fn answer_question(&self, id: &str, n: u32, k: usize, answer: Answer) {
        self.inner.edit_question(id, n, k, |q| {
            if answer.fits(&q.question) {
                // One the agent knows already is replaced: the new one says so.
                if let Some(t) = q.answer.as_ref().filter(|t| t.told) {
                    q.was = Some(t.answer.words(&q.question));
                }
                take(q, answer);
            }
        });
    }

    /// "Accept all": every question of sets `sets` of conversation `id` (those the user saw)
    /// that waits and carries a recommended choice takes it, as the user's answer.
    pub fn accept_questions(&self, id: &str, sets: &[u32]) {
        let mut any = false;
        self.inner.convs.lock().update(id, |m| {
            for q in m
                .questions
                .iter_mut()
                .filter(|s| sets.contains(&s.n))
                .flat_map(|s| &mut s.questions)
            {
                if q.answer.is_none()
                    && let Some(answer) = recommended(&q.question)
                {
                    take(q, answer);
                    any = true;
                }
            }
        });
        if any {
            self.inner.settle(id);
        }
    }

    /// "Change": question `k` of set `n` of conversation `id`, answered on its own or already
    /// told to the agent, waits again for the user's answer, which says it replaces the one the
    /// agent was told.
    pub fn change_question(&self, id: &str, n: u32, k: usize) {
        self.inner.edit_question(id, n, k, |q| {
            if let Some(t) = q.answer.take() {
                // Not told yet, it was never the agent's: nothing to say it replaces.
                if t.told {
                    q.was = Some(t.answer.words(&q.question));
                }
            }
        });
    }

    /// "Always": the answer to question `k` of set `n` of conversation `id`, written as a rule in
    /// the instructions file of its first folder (`always`), off the caller's thread.
    pub fn always(
        &self,
        id: &str,
        n: u32,
        k: usize,
    ) -> impl std::future::Future<Output = Result<always::Rule, always::Refused>> + Send + 'static
    {
        let (tx, rx) = oneshot::channel();
        match self.always_target(id, n, k) {
            None => {
                let _ = tx.send(Err(always::Refused::Nothing));
            }
            Some((file, question, line)) => {
                self.inner.rt.spawn_blocking(move || {
                    let _ = tx.send(always::write(&file, &question, &line));
                });
            }
        }
        async move {
            rx.await.unwrap_or_else(|_| {
                tracing::warn!("a rule's write stopped before it said what came of it");
                Err(always::Refused::Nothing)
            })
        }
    }

    /// The rule "Always" writes for question `k` of set `n` of conversation `id`, as its file
    /// holds it now (a gesture sent again to a new host: the first one may have written it).
    pub fn always_found(&self, id: &str, n: u32, k: usize) -> Option<always::Rule> {
        let (file, _, line) = self.always_target(id, n, k)?;
        always::found(&file, &line)
    }

    /// Where the rule for question `k` of set `n` of conversation `id` goes, its question and
    /// its line; None: no folder, no answer, or a secret (no rule to keep in a file the agent
    /// reads).
    fn always_target(&self, id: &str, n: u32, k: usize) -> Option<(PathBuf, String, String)> {
        // The file its agent reads: Codex's for a ChatGPT account, Claude Code's otherwise.
        let codex = self.inner.pick_of(id).is_some_and(|p| {
            self.inner
                .config
                .read()
                .connector(&p.connector)
                .is_some_and(|c| c.kind == crate::config::ConnectorKind::ChatgptAccount)
        });
        let convs = self.inner.convs.lock();
        let m = convs.get(id)?;
        let q = m.questions.iter().find(|s| s.n == n)?.questions.get(k)?;
        if !always_offered(m, q) {
            return None;
        }
        let answer = q.answer.as_ref()?.answer.words(&q.question);
        let line = always::line(&q.question.text, &answer);
        // Owned: the file is written off the list's lock.
        Some((
            always::file_in(m.folders.first()?, codex),
            q.question.text.clone(),
            line,
        ))
    }

    /// The notice's Undo of "Always": the rule taken back out of its file. Whether it was there.
    pub fn always_undo(
        &self,
        rule: always::Rule,
    ) -> impl std::future::Future<Output = bool> + Send + 'static {
        let (tx, rx) = oneshot::channel();
        self.inner.rt.spawn_blocking(move || {
            let _ = tx.send(always::unwrite(&rule));
        });
        async move {
            rx.await.unwrap_or_else(|_| {
                tracing::warn!("a rule's undo stopped before it said what came of it");
                false
            })
        }
    }

    /// Conversation `id`'s Auto mode for its agent's questions; None: as the settings say.
    /// Switched on, the questions waiting that carry a recommended choice take it at once.
    pub fn set_auto_answers(&self, id: &str, on: Option<bool>) {
        self.inner.convs.lock().update(id, |m| m.auto_answers = on);
        self.inner.emit_conversations();
        self.inner.auto_now(id);
    }
}

impl Inner {
    /// The settings' Auto mode changed: each conversation with questions waiting takes their
    /// recommended choices if it now follows an Auto mode that is on.
    pub(crate) fn auto_everywhere(self: &Arc<Self>) {
        // Borrowed scan avoids cloning every Meta; only ids with open questions are cloned out of
        // the lock so each conversation settles on its own.
        let ids: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| open(&m.questions) > 0)
            .map(|m| m.id.clone())
            .collect();
        for id in ids {
            self.auto_now(&id);
        }
    }

    /// The Auto mode is on for conversation `id`: its questions waiting that carry a recommended
    /// choice take it now (the agent is told by the message or the call, as for any answer).
    pub(crate) fn auto_now(self: &Arc<Self>, id: &str) {
        if !self.auto_answers(id) {
            return;
        }
        let mut any = false;
        self.convs.lock().update(id, |m| {
            for q in m.questions.iter_mut().flat_map(|s| &mut s.questions) {
                if q.answer.is_none()
                    && q.was.is_none()
                    && let Some(answer) = recommended(&q.question)
                {
                    q.answer = Some(Taken {
                        answer,
                        auto: true,
                        told: false,
                    });
                    any = true;
                }
            }
        });
        if any {
            self.settle(id);
        }
    }
}
