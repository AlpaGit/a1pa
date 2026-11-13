//! a1pa from a shell (item 10 of the third list of reprises): `a1pa-tui run "…"`, `send <id> "…"`,
//! `ls`, `wait <id>`, `logs <id>`, `stop <id>`. The process is a client of the engine that runs
//! (`host::Front::client`), as the conversations' MCP server is; with none running, it starts
//! one first, a host with no screen detached from it (`hosted`), that stays as long as work goes
//! on (`hosted::keeps`) and lets the folder go to a window or a terminal that wants it. So what
//! the command does is what a1pa does: one engine, one memory, the same journal.
//!
//! A coding agent's shell carries `A1PA_CONVERSATION` (its conversation's id, set where a1pa
//! launches the CLI): a `run` it types starts a child of that conversation, as `start_chat` does
//! (never in a freer mode, in its folders), a `send` reaches the other conversation as
//! `message_chat` does, between the tool calls of its turn, and a `stop` stops another one as
//! `stop_chat` does. Its child's report reaches it as for any child: a `run` from an agent returns
//! at once, unless it asks to wait.
//!
//! Here, the engine's side: what the host answers the command line (`cli_child`, `cli_send`,
//! `cli_stop`, `cli_reply`, `cli_tail`), its words (`args`, `said`), when a conversation rests
//! (`rest`) and the detached host (`hosted`); the client itself is a front end, in the terminal's
//! crate (`alpaa_tui::command_line`), whose words for a turn's failure it shares.

pub mod args;
pub mod hosted;
pub mod offline;
mod rest;
pub mod said;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use alpaa_core::Pick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Engine, Inner};

/// The variable a1pa sets in the environment of the CLIs it launches: the id of the conversation
/// the call belongs to.
pub const CONVERSATION: &str = alpaa_core::CONVERSATION_VAR;

/// How many characters of a message `logs` shows, its head and its tail around what it cuts.
const SHOWN: usize = 4_000;

/// How long a command's read of a conversation (`cli_reply`) counts as a command waiting on it:
/// a wait reads at least every 2 s, a few reads late under load included. Meanwhile, a request
/// for the user's answer in it keeps the host (`Background::awaited`).
pub(crate) const AWAITED: std::time::Duration = std::time::Duration::from_secs(10);

impl Inner {
    /// Whether a command waits on conversation `id` now (it read it within `AWAITED`).
    pub(crate) fn awaited(&self, id: &str) -> bool {
        self.cli_awaited
            .lock()
            .get(id)
            .is_some_and(|at| at.elapsed() < AWAITED)
    }

    /// A command read conversation `id`: it waits on it.
    fn awaits(&self, id: &str) {
        let mut awaited = self.cli_awaited.lock();
        awaited.retain(|_, at| at.elapsed() < AWAITED);
        // Owned: the map keeps the id while the command waits, one per conversation.
        awaited.insert(id.to_string(), std::time::Instant::now());
    }
}

/// How many messages `logs` reads at most, whatever `-n` asks: the answer travels in one line.
const TAIL_MAX: u64 = 1_000;

/// A conversation's journal as the command line reads it.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// How many messages it holds.
    pub count: u64,
    /// The reply of its last turn, when that turn began at the message asked for or after it
    /// (empty: none, or none asked).
    pub text: String,
    /// Whether it rests (`rest::Rest`): nothing it or the conversations it started hold leads
    /// to another turn on its own.
    pub rest: bool,
    /// Whether one of them waits for the user's approval.
    pub asks: bool,
    /// Whether one of them waits to ask again on its own (a usage limit, an outage).
    pub waiting: bool,
    /// Whether work it left in the background still runs (its end opens another turn).
    pub jobs: bool,
    /// Whether its last turn began at the message asked for or after it (none asked: false).
    pub opened: bool,
}

/// A child started from an agent's shell: its id, and what the agent reads of it (as the
/// `start_chat` tool answers).
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub id: String,
    pub said: String,
}

/// One message as `logs` reads it: its first page, its kind as a model reads it, its text (its
/// pages joined, a long one cut at its middle, `shown`).
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logged {
    pub id: u64,
    pub kind: String,
    pub text: String,
}

/// A child's title: the first line of its task, cut on a word to about forty characters.
pub(crate) fn title_of(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    // Where its 41st character starts, if it has one: past 40 characters, it is cut.
    let Some((end, _)) = line.char_indices().nth(40) else {
        // Owned: the meta keeps it.
        return line.to_string();
    };
    let cut = &line[..end];
    let cut = match cut.rfind(' ') {
        Some(k) if k > 16 => &cut[..k],
        _ => cut,
    };
    // Allocated: the title with its mark that it goes on, once.
    format!("{}…", cut.trim_end())
}

/// A message as `logs` shows it: whole up to `SHOWN` characters, else its head and its tail with
/// what is cut between them counted, as a tool's output is cut.
pub(crate) fn shown(line: &str) -> std::borrow::Cow<'_, str> {
    let n = line.chars().count();
    if n <= SHOWN {
        return line.into();
    }
    let half = SHOWN / 2;
    // Allocated: the line cut, its head, its tail and the whole, once per long message shown.
    let head: String = line.chars().take(half).collect();
    let tail: String = line.chars().skip(n - half).collect();
    format!("{head}\n[... {} characters cut ...]\n{tail}", n - SHOWN).into()
}

impl Inner {
    /// What a `run` asks of a child: its title, its task, and where and on what it runs, as the
    /// `start_chat` tool takes them; a preset's values in place of the pick when one is named, or
    /// a ready-made agent as `start_chat`'s `agent` names it (resolved when the child starts).
    /// Err: no agent nor preset of that name.
    fn child_input(
        &self,
        text: &str,
        folders: &[PathBuf],
        pick: Option<&Pick>,
        preset: Option<&str>,
    ) -> Result<Value, String> {
        // Allocated: the input the tool's handler reads, once per child.
        let mut input = json!({ "title": title_of(text), "task": text });
        if !folders.is_empty() {
            // Owned: the tool reads its folders as text.
            let list: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
            input["folders"] = json!(list);
        }
        // The preset's connector, for its effort: kept only for a model on the same connector.
        let mut preset_connector = None;
        if let Some(name) = preset {
            let cfg = self.config.read();
            // One whose connector is gone is never applied, as everywhere.
            match crate::presets::usable(&cfg).find(|(_, p)| p.name == name) {
                Some((_, p)) => {
                    // Copied: compared with a model named on the line.
                    preset_connector = Some(p.connector.clone());
                    input["connector"] = json!(p.connector);
                    input["model"] = json!(p.model);
                    if let Some(e) = &p.effort {
                        input["effort"] = json!(e);
                    }
                    if let Some(m) = p.mode {
                        input["mode"] = json!(m);
                    }
                }
                // A ready-made agent the agents see, or a preset whatever its case: the child
                // starts as `start_chat` starts one, its connector and model rule resolved then.
                None if crate::ready::Agent::named(name)
                    .is_some_and(|a| crate::ready::shown(&cfg, a))
                    || crate::presets::named(&cfg, name, false).is_some() =>
                {
                    input["agent"] = json!(name);
                }
                None => return Err(no_agent(&cfg, name)),
            }
        }
        // A model named on the line wins over the preset's; the preset's effort stays only on
        // its own connector (another model may not offer it).
        if let Some(p) = pick {
            if preset_connector.as_deref() != Some(p.connector.as_str())
                && let Some(map) = input.as_object_mut()
            {
                map.remove("effort");
            }
            input["connector"] = json!(p.connector);
            input["model"] = json!(p.model);
            if let Some(e) = &p.effort {
                input["effort"] = json!(e);
            }
        }
        Ok(input)
    }
}

/// What an agent reads of a `-p` that names no agent nor preset: those it may name.
fn no_agent(cfg: &crate::config::Config, name: &str) -> String {
    // Borrowed: the names said, once.
    let agents: Vec<&str> = crate::ready::Agent::ALL
        .into_iter()
        .filter(|a| crate::ready::shown(cfg, *a))
        .map(crate::ready::Agent::name)
        .collect();
    let presets: Vec<&str> = crate::presets::usable(cfg)
        .map(|(_, p)| p.name.as_str())
        .collect();
    // Allocated: the answer, once.
    let mut said = format!("No agent or preset \"{name}\"");
    if agents.is_empty() && presets.is_empty() {
        said.push_str(": the user has none.");
    }
    for (head, names) in [(". The agents: ", &agents), (". The presets: ", &presets)] {
        for (k, n) in names.iter().enumerate() {
            said.push_str(if k == 0 { head } else { ", " });
            said.push_str(n);
        }
    }
    if !said.ends_with('.') {
        said.push('.');
    }
    said
}

impl Engine {
    /// A child of conversation `parent`, started by a `run` its agent typed, as the ready-made
    /// agent or the preset `preset` names (a model given wins over it): its id and the agent's
    /// words; Err: why not, in the words the agent reads.
    pub fn cli_child(
        &self,
        parent: &str,
        text: &str,
        folders: Vec<PathBuf>,
        pick: Option<Pick>,
        preset: Option<String>,
    ) -> impl Future<Output = Result<Started, String>> + Send + use<> {
        let input = self
            .inner
            .child_input(text, &folders, pick.as_ref(), preset.as_deref());
        // Shared with the task; the parent's id owned for it.
        let (inner, parent) = (Arc::clone(&self.inner), parent.to_string());
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            let started = match input {
                Ok(input) => inner.start_child(&parent, &input).await,
                Err(said) => Err(said),
            };
            let _ = tx.send(started.map(|(id, title, connector, model)| Started {
                said: crate::subchats::prompt::started(&id, &title, &connector, &model),
                id,
            }));
        });
        async move {
            rx.await
                .unwrap_or_else(|_| Err("a1pa is closing: ask again.".into()))
        }
    }

    /// The child a `run` asked for when it was first sent at `since` (ms) and is sent again to
    /// this host (its first host left before answering): made already under the same parent and
    /// title since then, it is the answer, and none is made twice.
    pub fn cli_child_again(&self, parent: &str, text: &str, since: i64) -> Option<Started> {
        let title = title_of(text);
        let convs = self.inner.convs.lock();
        let m = convs.iter().find(|m| {
            m.launched_by.as_deref() == Some(parent)
                && m.trashed.is_none()
                && m.created >= since
                && m.title == title
        })?;
        let (connector, model) = m
            .pick
            .as_ref()
            .map_or(("", ""), |p| (p.connector.as_str(), p.model.as_str()));
        Some(Started {
            said: crate::subchats::prompt::started(&m.id, &m.title, connector, model),
            // Owned: the answer names the child.
            id: m.id.clone(),
        })
    }

    /// How many messages conversation `id` holds, its journal opened if it is not: where the
    /// reply to a message sent now starts. None: no such conversation, or one that could not be
    /// opened.
    pub fn cli_count(&self, id: &str) -> impl Future<Output = Option<u64>> + Send + use<> {
        let read = self.cli_reply(id, None);
        async move { read.await.map(|r| r.count) }
    }

    /// Conversation `from`'s words to conversation `to`, from a `send` its agent typed, as
    /// `message_chat` sends them: what the agent reads; Err: why not.
    pub fn cli_mail(&self, from: &str, to: &str, text: &str) -> Result<String, String> {
        let title = self.inner.mail_chat(from, to, text)?;
        Ok(crate::subchats::prompt::sent(to, &title))
    }

    /// A `stop` typed in a shell: from an agent's (`from`, its conversation), as `stop_chat`
    /// stops another conversation, what the agent reads (Err: nothing was stopped); from a
    /// person's, the user's own Stop.
    pub fn cli_stop(&self, id: &str, from: Option<&str>) -> Result<String, String> {
        match from {
            Some(caller) => self
                .inner
                .stop_other(caller, id)
                // Owned: the words travel to the command line.
                .map(str::to_string)
                // Owned: the words travel to the command line.
                .map_err(std::borrow::Cow::into_owned),
            None => {
                let live = self
                    .inner
                    .convs
                    .lock()
                    .get(id)
                    .is_some_and(|m| m.trashed.is_none());
                if !live {
                    return Err(crate::subchats::prompt::no_chat(id));
                }
                self.stop(id);
                // Empty, allocating nothing: a person's stop says nothing.
                Ok(String::new())
            }
        }
    }

    /// Conversation `id`'s journal as the command line reads it: its count, whether it rests,
    /// and the reply of its last turn when that turn began at message `after` or later (none
    /// asked: no text). None: no such conversation, or one that could not be opened.
    pub fn cli_reply(
        &self,
        id: &str,
        after: Option<u64>,
    ) -> impl Future<Output = Option<Reply>> + Send + use<> {
        self.inner.awaits(id);
        // Shared with the task; the id owned for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            let live = inner
                .convs
                .lock()
                .get(&id)
                .is_some_and(|m| m.trashed.is_none());
            let chat = match live {
                true => inner.chat(&id).await,
                false => None,
            };
            let read = chat.map(|chat| {
                // The rest read before the reply: at rest then, nothing is logged after it but
                // a turn begun since (another front end's message), whose reply is the latest
                // word. Where the last turn began, as the engine noted it (a review with no
                // finding, a goal's verdict or held mail logged after the reply open none);
                // after a restart, read in the journal.
                let rest = inner.rest_of(&id);
                let start = chat
                    .st
                    .lock()
                    .turn_from
                    .unwrap_or_else(|| crate::subchats::turn_start(&chat.mem));
                // The reply only once it rests: a wait reads often, the journal once.
                let text = after
                    .filter(|_| rest.rest)
                    .map(|a| crate::subchats::last_reply(&chat, Some(a.max(start))));
                Reply {
                    count: chat.mem.count(),
                    text: text.unwrap_or_default(),
                    rest: rest.rest,
                    asks: rest.asks,
                    waiting: rest.waiting,
                    jobs: rest.jobs,
                    opened: after.is_some_and(|a| start >= a),
                }
            });
            let _ = tx.send(read);
        });
        async move { rx.await.ok().flatten() }
    }

    /// Conversation `id`'s last `n` messages (`TAIL_MAX` at most), each with its pages joined, a
    /// long one cut at its middle (`shown`), the oldest first; read off the runtime's threads (a
    /// journal read from the disk). None: no such conversation, or one that could not be opened.
    pub fn cli_tail(
        &self,
        id: &str,
        n: u64,
    ) -> impl Future<Output = Option<Vec<Logged>>> + Send + use<> {
        // Shared with the task; the id owned for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            let live = inner
                .convs
                .lock()
                .get(&id)
                .is_some_and(|m| m.trashed.is_none());
            let chat = match live {
                true => inner.chat(&id).await,
                false => None,
            };
            let read = match chat {
                None => None,
                Some(chat) => tokio::task::spawn_blocking(move || tail(&chat.mem, n))
                    .await
                    .ok(),
            };
            let _ = tx.send(read);
        });
        async move { rx.await.ok().flatten() }
    }
}

/// The last `n` messages of `mem` (`TAIL_MAX` at most), each from its first page to its last,
/// the oldest first.
fn tail(mem: &alpaa_memory::Memory, n: u64) -> Vec<Logged> {
    tail_of(mem.count(), |i| mem.message(i), |a, b| mem.say(a, b).0, n)
}

/// The last `n` messages (`TAIL_MAX` at most) of a journal of `count` pages, read by `page`, a
/// message's pages joined by `say`: each from its first page to its last, the oldest first.
fn tail_of(
    count: u64,
    page: impl Fn(u64) -> Option<alpaa_memory::Root>,
    say: impl Fn(u64, u64) -> String,
    n: u64,
) -> Vec<Logged> {
    // Allocated: the messages read, once per command.
    let mut out = Vec::new();
    let mut end = count;
    while end > 0 && (out.len() as u64) < n.clamp(1, TAIL_MAX) {
        let Some(last) = page(end - 1) else {
            end -= 1;
            continue;
        };
        // Its first page: the pages before it that say more follows, of its kind.
        let mut start = end - 1;
        while start > 0 && page(start - 1).is_some_and(|p| p.more && p.kind == last.kind) {
            start -= 1;
        }
        let text = say(start, end);
        // As a model reads it: an imported chat's AI is "ai".
        let kind = match last.imported
            && matches!(last.kind, alpaa_core::Kind::Agent | alpaa_core::Kind::Tool)
        {
            true => "ai",
            false => last.kind.tag(),
        };
        out.push(Logged {
            id: start,
            // Owned: the answer keeps them.
            kind: kind.to_string(),
            text: shown(&text).into_owned(),
        });
        end = start;
    }
    out.reverse();
    out
}
