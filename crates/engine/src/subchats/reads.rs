//! The tools that only read (`list_chats`, `read_chat`, `list_models`): what a conversation's
//! agent learns of the other conversations and of the connectors, in words for a model.

use std::fmt::Write as _;
use std::sync::Arc;

use alpaa_core::{Kind, Pick};
use serde_json::Value;

use super::prompt;
use super::tools::field;
use crate::activity::Activity;
use crate::connect::Offering;
use crate::conversations::Meta;
use crate::{ConnectorView, Inner};

/// How many conversations not started by the caller `list_chats` names.
const OTHERS: usize = 20;

impl Inner {
    pub(super) fn list_chats(&self, caller: &str) -> String {
        // Copied: the few conversations named, the most recent first, out of the list's lock
        // (their states are read after it).
        let named: Vec<(Meta, bool)> = {
            let convs = self.convs.lock();
            let caller_root = root_id(&convs, caller);
            // Borrowed: the list's own metas with their family's root, sorted once per call; the
            // caller's own branch family is left out so a branch never mistakes another version
            // of itself for a separate chat.
            let mut live: Vec<(&Meta, &str)> = convs
                .iter()
                .filter(|m| m.trashed.is_none() && m.room.is_none())
                .map(|m| (m, root_id(&convs, &m.id)))
                .filter(|(_, root)| *root != caller_root)
                .collect();
            live.sort_by(|(a, _), (b, _)| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
            // Borrowed roots: the families the caller started a member of. A branch the user went
            // on in is still the chat it started, though only the first version names it.
            let started: std::collections::HashSet<&str> = live
                .iter()
                .filter(|(m, _)| m.launched_by.as_deref() == Some(caller))
                .map(|(_, root)| *root)
                .collect();
            // Borrowed roots: each family is named once, by its most recent member.
            let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
            let mut mine: Vec<(Meta, bool)> = Vec::new();
            let mut others: Vec<(Meta, bool)> = Vec::new();
            for &(m, root) in &live {
                if !seen.insert(root) {
                    continue;
                }
                if started.contains(root) {
                    mine.push((m.clone(), true));
                } else if others.len() < OTHERS {
                    others.push((m.clone(), false));
                }
            }
            mine.append(&mut others);
            mine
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

    pub(super) async fn read_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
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

    pub(super) fn list_models(&self, caller: &str) -> String {
        let views = self.connector_views();
        // The caller's own connector and model, marked: an agent picking another provider knows
        // which one is its own.
        let mine = self.pick_of(caller);
        if views.is_empty() {
            return prompt::NO_CONNECTOR.into();
        }
        // A conversation whose start_chat takes `agent` starts one by its name; an older one
        // copies its values (its tools stay as they were, for its cache).
        let by_name = self.agent_param(caller);
        let cfg = self.config.read();
        // The ready-made agents first, resolved for this chat, then the connectors, then the
        // user's presets with their notes (no preset is ever in force). Allocated: the answer,
        // once per call.
        let mut out = crate::ready::for_agents(&cfg, mine.as_ref(), &views, by_name);
        for v in &views {
            out.push_str(&connector_words(v, mine.as_ref()));
        }
        // Several accounts of one provider: which of them runs a chat started here is a1pa's
        // choice (`chat::switch::started`). Said where the agent reads them, so it weighs models
        // and not accounts; in this answer rather than in the tools, which stay as they are for
        // the cache and would carry the words in every turn.
        let several = views.iter().any(|v| {
            let kind = v.config.kind;
            kind.is_account() && views.iter().filter(|o| o.config.kind == kind).count() > 1
        });
        if several {
            out.push_str(prompt::ACCOUNTS);
        }
        out.push_str(&crate::presets::for_agents(&cfg, by_name));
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

/// Topmost existing ancestor of `id` through its branch chain; `id` itself when it is no branch
/// (or when its parent is gone). Cycle-safe via tortoise and hare.
fn root_id<'a>(convs: &'a crate::conversations::Conversations, id: &'a str) -> &'a str {
    let step = |at: &'a str| {
        convs
            .get(at)
            .and_then(|m| m.parent.as_ref())
            .and_then(|p| convs.get(&p.id))
            .map(|p| p.id.as_str())
    };
    let mut at = convs.get(id).map_or(id, |m| m.id.as_str());
    let mut fast = at;
    while let Some(next) = step(at) {
        at = next;
        if let Some(f) = step(fast).and_then(step) {
            fast = f;
            if fast == at {
                break;
            }
        }
    }
    at
}

/// Where the last turn of a conversation began: the first page of its last message that starts
/// a turn (the user's, or a report). A bounded walk back.
pub(crate) fn turn_start(mem: &alpaa_memory::Memory) -> u64 {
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
