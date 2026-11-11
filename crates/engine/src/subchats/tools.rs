//! The tools a conversation's agent uses to start, write to, read and stop other conversations
//! (`prompt::specs`): the same handlers for the local MCP server (a CLI's agent) and for our loop
//! (an API's turns). A misuse answers how to call the tool, never an error the model can't act on.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use alpaa_core::{Kind, Mode, Pick, ToolSpec};
use serde_json::Value;

use super::prompt::{self, LIST, MESSAGE, MODELS, READ, START, STOP};
use crate::activity::Activity;
use crate::connect::Offering;
use crate::conversations::Meta;
use crate::{ConnectorView, Inner};

/// How many conversations not started by the caller `list_chats` names.
const OTHERS: usize = 20;

impl Inner {
    /// Tool `name`, called by conversation `caller`'s agent with `input`: what it answers.
    pub(crate) async fn subchat_tool(
        self: &Arc<Self>,
        caller: &str,
        name: &str,
        input: &Value,
    ) -> String {
        // Built once for the process: the schemas each call is mended against.
        static SPECS: OnceLock<Vec<ToolSpec>> = OnceLock::new();
        // Mended against its schema first: the local MCP server's calls come here as sent.
        let input = match SPECS
            .get_or_init(prompt::specs)
            .iter()
            .find(|s| s.name == name)
        {
            // Cloned: the repair owns what it mends (a call's few fields).
            Some(spec) => alpaa_core::repair_input(input.clone(), &spec.schema),
            None => return prompt::no_chat(name),
        };
        match name {
            START => self.start_chat(caller, &input).await,
            MESSAGE => self.message_chat(caller, &input),
            LIST => self.list_chats(caller),
            READ => self.read_chat(caller, &input).await,
            STOP => self.stop_chat(caller, &input),
            MODELS => self.list_models(caller),
            _ => prompt::no_chat(name),
        }
    }

    async fn start_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let (Some(title), Some(task)) = (field(input, "title"), field(input, "task")) else {
            return prompt::NEEDS.into();
        };
        // Copied: what the child takes of its parent outlives the list's lock.
        let Some(parent) = self.convs.lock().get(caller).cloned() else {
            return prompt::no_chat(caller);
        };
        let pick = match self.child_pick(caller, input) {
            Ok(pick) => pick,
            Err(said) => return said,
        };
        // Never freer than its parent: an agent asked before it acts never starts one that is
        // not. A mode that does not read is its parent's.
        let parent_mode = self.mode_of(caller);
        let rank = |m: Mode| Mode::ALL.iter().position(|x| *x == m);
        let mode = match field(input, "mode").and_then(|m| serde_json::from_value(m.into()).ok()) {
            Some(m) if rank(m) <= rank(parent_mode) => m,
            _ => parent_mode,
        };
        let folders = match input.get("folders").and_then(Value::as_array) {
            Some(list) if !list.is_empty() => {
                // Owned: the meta keeps them.
                let mut folders = Vec::with_capacity(list.len());
                for f in list.iter().filter_map(Value::as_str) {
                    let path = std::path::PathBuf::from(f.trim());
                    if !path.is_absolute() || !path.is_dir() {
                        return prompt::bad_folder(f);
                    }
                    folders.push(path);
                }
                folders
            }
            _ => parent.folders,
        };
        let context = if input.get("context").and_then(Value::as_bool) == Some(true) {
            self.key_points(caller, &parent.title).await
        } else {
            None
        };
        let (connector, model) = (pick.connector.clone(), pick.model.clone());
        // Its task, in its meta from its first write: a crash never leaves it made without it.
        let text = prompt::task(&parent.title, caller, task, context.as_deref());
        let child = {
            let mut convs = self.convs.lock();
            // Owned: the meta keeps its title.
            let m = convs.create(Some(pick), None, title.to_string(), folders);
            convs.update(&m.id, |m| {
                // Owned: the child keeps who started it.
                m.launched_by = Some(caller.to_string());
                // The parent's own choice kept as it is (none: the settings'), any other written.
                m.mode = if mode == parent_mode {
                    parent.mode
                } else {
                    Some(mode)
                };
                m.mail.push(crate::conversations::Mail { at: None, text });
            });
            m.id
        };
        self.emit_conversations();
        // Its task first, at once: nothing to gather before it.
        super::mail::arm(self, &child, Duration::ZERO);
        prompt::started(&child, title, &connector, &model)
    }

    /// What a child runs on: its parent's pick, with the connector, model and effort the agent
    /// asked for. Err: what to answer instead.
    pub(crate) fn child_pick(&self, caller: &str, input: &Value) -> Result<Pick, String> {
        let base = self.pick_of(caller).ok_or(prompt::NO_CONNECTOR)?;
        let connector = field(input, "connector");
        let model = field(input, "model");
        if connector.is_none() && model.is_none() {
            return Ok(Pick {
                effort: field(input, "effort").map(str::to_string).or(base.effort),
                ..base
            });
        }
        let connector = connector.unwrap_or(&base.connector);
        let views = self.connector_views();
        let Some(view) = views.iter().find(|v| v.config.id == connector) else {
            return Err(prompt::unknown_connector(connector));
        };
        let offering = Offering::of(view);
        let models = offering.models();
        let model = match model {
            Some(m) if models.contains(&m) => m,
            Some(m) => return Err(prompt::unknown_model(connector, m)),
            None if connector == base.connector => base.model.as_str(),
            None => models
                .first()
                .copied()
                .ok_or_else(|| prompt::unknown_connector(connector))?,
        };
        Ok(Pick {
            // Owned: the child's meta keeps its pick.
            connector: connector.to_string(),
            model: model.to_string(),
            effort: field(input, "effort").map(str::to_string),
            speed: None,
        })
    }

    /// Conversation `id`'s key points, as the context of another conversation hands them; None:
    /// its memory says nothing yet.
    async fn key_points(self: &Arc<Self>, id: &str, title: &str) -> Option<String> {
        let chat = self.chat(id).await?;
        let lines = chat.mem.lines_for(true);
        crate::plus::context::file(crate::plus::context::Shape::Points, title, &lines)
            .map(|taken| taken.text)
    }

    fn message_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let (Some(id), Some(text)) = (field(input, "id"), field(input, "text")) else {
            return prompt::NEEDS_TEXT.into();
        };
        if id == caller {
            return prompt::NOT_SELF.into();
        }
        // Copied: the titles outlive the list's lock.
        let (from_title, to) = {
            let convs = self.convs.lock();
            let Some(from) = convs.get(caller).map(|m| m.title.clone()) else {
                return prompt::no_chat(caller);
            };
            // Its report reaches the caller anyway when the caller is its child (or theirs);
            // the other way, writing to one of those that started it must never wake it back.
            let mut above = false;
            let mut at = convs.get(caller);
            for _ in 0..64 {
                match at.and_then(|m| m.launched_by.as_deref()) {
                    Some(by) if by == id => {
                        above = true;
                        break;
                    }
                    Some(by) => at = convs.get(by),
                    None => break,
                }
            }
            // A room is written in with `room_post`, by its members only (`rooms`).
            let to = convs
                .get(id)
                .filter(|m| m.trashed.is_none() && m.room.is_none())
                .map(|m| {
                    let child = m.launched_by.as_deref() == Some(caller);
                    (m.title.clone(), child || above)
                });
            (from, to)
        };
        let Some((title, reports_anyway)) = to else {
            return prompt::no_chat(id);
        };
        if !self.post_mail(id, prompt::wrote(&from_title, caller, text)) {
            return prompt::no_chat(id);
        }
        // Its next report comes back to the one that wrote, but where reports go the other way.
        if !reports_anyway {
            self.convs.lock().update(id, |m| {
                if !m.answer_to.iter().any(|w| w == caller) {
                    // Owned: the meta keeps who waits for its report.
                    m.answer_to.push(caller.to_string());
                }
            });
        }
        prompt::sent(id, &title)
    }

    fn list_chats(&self, caller: &str) -> String {
        // Copied: the few conversations named, the most recent first, out of the list's lock
        // (their states are read after it).
        let named: Vec<(Meta, bool)> = {
            let convs = self.convs.lock();
            // Borrowed: the list's own metas, sorted once per call.
            let mut live: Vec<&Meta> = convs
                .iter()
                .filter(|m| m.trashed.is_none() && m.id != caller && m.room.is_none())
                .collect();
            live.sort_by_key(|m| std::cmp::Reverse(m.updated));
            let mine = |m: &&&Meta| m.launched_by.as_deref() == Some(caller);
            let others = live.iter().filter(|m| !mine(m)).take(OTHERS);
            live.iter()
                .filter(mine)
                .map(|m| ((*m).clone(), true))
                .chain(others.map(|m| ((*m).clone(), false)))
                .collect()
        };
        // Allocated: the answer, once per call.
        let mut out = String::new();
        for (m, mine) in &named {
            out.push_str(&self.chat_line(m));
            out.push_str(if *mine { " (started by you)\n" } else { "\n" });
        }
        if out.is_empty() {
            return "No other chat yet.".into();
        }
        out
    }

    /// One conversation in a line: its id, title, model and state.
    fn chat_line(&self, m: &Meta) -> String {
        let pick = m.pick.as_ref().map_or_else(String::new, |p| {
            // Allocated: the line's words.
            format!(" on {} {}", p.connector, p.model)
        });
        // Allocated: the line, once per conversation listed.
        format!(
            "{} \"{}\"{pick}: {}",
            m.id,
            prompt::name(&m.title),
            self.state_words(&m.id)
        )
    }

    fn state_words(&self, id: &str) -> &'static str {
        if self.approvals.waits(id) {
            "waits for the user's approval"
        } else if self.at_work(id) {
            "working"
        } else {
            "at rest"
        }
    }

    async fn read_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let Some(id) = field(input, "id") else {
            return prompt::NEEDS_ID.into();
        };
        // Copied: read outside the list's lock.
        let Some(m) = self
            .convs
            .lock()
            .get(id)
            .filter(|m| m.trashed.is_none())
            .cloned()
        else {
            return prompt::no_chat(id);
        };
        // Allocated: the answer, once per call; what follows is written into it.
        let mut out = self.chat_line(&m);
        out.push('\n');
        match &m.launched_by {
            Some(by) if by == caller => out.push_str("Started by you.\n"),
            Some(by) => {
                let _ = writeln!(out, "Started by chat {by}.");
            }
            None => {}
        }
        if m.folders.is_empty() {
            out.push_str("Folders: none (a chat).\n");
        } else {
            out.push_str("Folders: ");
            for (k, f) in m.folders.iter().enumerate() {
                let _ = write!(out, "{}{}", if k > 0 { ", " } else { "" }, f.display());
            }
            out.push('\n');
        }
        let Some(chat) = self.chat(id).await else {
            out.push_str("Its messages can't be read now.\n");
            return out;
        };
        let mem = &chat.mem;
        let from = turn_start(mem);
        let mut act = Activity::default();
        for i in from..mem.count() {
            match mem.message(i) {
                Some(r) if r.kind == Kind::Tool => act.call(&r.text),
                Some(r) if r.kind == Kind::Echo => act.result(&r.text),
                _ => {}
            }
        }
        let _ = writeln!(out, "Its last turn: {}.", steps(&act));
        let reply = super::last_reply(&chat, None);
        match reply.trim() {
            "" => out.push_str("No reply yet."),
            r => {
                out.push_str("Its last reply:\n\n");
                out.push_str(r);
            }
        }
        out
    }

    fn stop_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let Some(id) = field(input, "id") else {
            return prompt::NEEDS_ID.into();
        };
        if id == caller {
            return prompt::NOT_SELF.into();
        }
        if self.convs.lock().get(id).is_none() {
            return prompt::no_chat(id);
        }
        // Shared with this call: the conversation's handle, to stop it.
        let chat = self.chats.lock().get(id).map(Arc::clone);
        let Some(chat) = chat.filter(|_| self.at_work(id)) else {
            return prompt::AT_REST.into();
        };
        // Its report says who stopped it, to all but that one (`turn_ended`).
        self.subchats
            .stopped_by
            .lock()
            // Owned: kept until the turn's end reads it.
            .insert(id.to_string(), caller.to_string());
        crate::chat::stop(self, &chat);
        prompt::STOPPED.into()
    }

    fn list_models(&self, caller: &str) -> String {
        let views = self.connector_views();
        // The caller's own connector and model, marked: an agent picking another provider knows
        // which one is its own.
        let mine = self.pick_of(caller);
        // Allocated: the answer, once per call.
        let mut out = String::new();
        for v in &views {
            out.push_str(&connector_words(v, mine.as_ref()));
        }
        if out.is_empty() {
            return prompt::NO_CONNECTOR.into();
        }
        // The user's presets after the connectors, with their notes: the agent copies one's
        // values into `start_chat` (no preset is ever in force).
        out.push_str(&crate::presets::for_agents(&self.config.read()));
        out
    }
}

/// A connector, its models with their efforts, and its coding agent's modes, as `list_models`
/// says them.
fn connector_words(v: &ConnectorView, mine: Option<&Pick>) -> String {
    let offering = Offering::of(v);
    let here = mine.filter(|p| p.connector == v.config.id);
    // Allocated: the connector's lines.
    let mut out = format!("{} ({})", v.config.id, v.config.name);
    if here.is_some() {
        out.push_str(", this chat's");
    }
    if !v.link.reachable() {
        out.push_str(", signed out or not installed");
    }
    out.push_str(":\n");
    for model in offering.models() {
        let efforts = offering.efforts(model);
        let _ = write!(out, "  {model}");
        if !efforts.is_empty() {
            let _ = write!(out, " (efforts: {})", efforts.join(", "));
        }
        if here.is_some_and(|p| p.model == model) {
            out.push_str(" (this chat)");
        }
        out.push('\n');
    }
    if !v.modes.is_empty() {
        // Allocated: the modes' names, once per connector.
        let modes: Vec<String> = v
            .modes
            .iter()
            .filter_map(|m| serde_json::to_value(m).ok())
            .filter_map(|m| m.as_str().map(str::to_string))
            .collect();
        let _ = writeln!(out, "  modes in folders: {}", modes.join(", "));
    }
    out
}

/// What a turn's tool calls did, in a few words for a model.
fn steps(a: &Activity) -> String {
    // Allocated: the words, once per call.
    let mut parts = Vec::new();
    let mut say = |n: usize, one: &str, many: &str| match n {
        0 => {}
        1 => parts.push(format!("1 {one}")),
        n => parts.push(format!("{n} {many}")),
    };
    say(a.files_read(), "file read", "files read");
    say(a.files_changed(), "file changed", "files changed");
    say(a.commands, "command", "commands");
    say(a.searches, "search", "searches");
    say(a.web, "web lookup", "web lookups");
    say(a.memory, "memory lookup", "memory lookups");
    say(a.agents, "subagent", "subagents");
    say(a.other, "other tool call", "other tool calls");
    say(a.running(), "call running", "calls running");
    if parts.is_empty() {
        return "no tool call".into();
    }
    parts.join(", ")
}

/// Where the last turn of a conversation began: the first page of its last message that starts
/// a turn (the user's, or a report). A bounded walk back.
fn turn_start(mem: &alpaa_memory::Memory) -> u64 {
    let count = mem.count();
    let mut i = count;
    while i > 0 && count - i < 4_096 {
        let Some(r) = mem.message(i - 1) else {
            break;
        };
        if r.kind.starts_turn() {
            let mut start = i - 1;
            while start > 0
                && mem
                    .message(start - 1)
                    .is_some_and(|p| p.more && p.kind == r.kind)
            {
                start -= 1;
            }
            return start;
        }
        i -= 1;
    }
    i
}

/// A string field of a tool's input, trimmed; None: absent or empty.
fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
