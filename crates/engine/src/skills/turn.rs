//! Skills in a1pa's turns (docs/CONNECTORS.md §6.12, docs/MEMORY.md §7.4): every turn of a
//! conversation reads one block before its view, the same while its skills stay the same: the
//! present skills whole, then the offered ones by name and description, which the model loads
//! with the `skill` tool when a task matches, as a coding agent's CLI does. A coding agent of
//! Claude Code or Codex lists the offered ones itself (a1pa's plugin, its roots): its block holds
//! the present ones only. Compactions get none.

use std::sync::Arc;

use alpaa_core::ToolSpec;
use serde_json::{Value, json};

use super::State;
use super::engine::Judged;
use crate::Inner;
use crate::context::SkillShare;

/// The tool that loads a skill.
pub const NAME: &str = "skill";

/// The tool's definition: the same in every conversation, so a turn's tools never change.
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME.into(),
        description: "Load a skill listed in the Skills block by its name: its instructions whole, to follow for the task at hand.".into(),
        schema: json!({
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": ["name"],
        }),
    }
}

/// A skill file's body: what follows its header.
fn body(text: &str) -> &str {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rest = text;
    let mut first = true;
    // The header: a `---` line, its fields, a closing `---` line (the file's last, perhaps).
    while !rest.is_empty() {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let closing = line.trim_end_matches('\r').trim_end() == "---";
        if first && !closing {
            return text.trim();
        }
        rest = after;
        if closing && !first {
            return rest.trim();
        }
        first = false;
    }
    text.trim()
}

/// How a turn's model reaches the skills its block does not give whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// By the `skill` tool, from the block's own list (our loop for a model with tools, the
    /// local MCP server for a CLI).
    Tool,
    /// Its CLI lists them itself (a1pa's plugin): the block points to that list.
    Agent,
    /// By nothing: a model without tools reads the present ones only.
    Nothing,
}

impl Reach {
    /// `lists`: the agent's CLI got a1pa's plugin and lists the skills itself; `loads`: a tool to
    /// load one reaches the model (our loop with tools, the local MCP server).
    pub(crate) fn of(lists: bool, loads: bool) -> Reach {
        match (lists, loads) {
            (true, _) => Reach::Agent,
            (false, true) => Reach::Tool,
            (false, false) => Reach::Nothing,
        }
    }
}

/// A turn's skills block, and what each skill in it weighs (where its context goes, item 41).
pub(crate) struct Written {
    pub text: String,
    pub each: Vec<SkillShare>,
}

/// The block a turn reads before its view for skills `judged` (`written`), its text alone.
pub(crate) fn block(judged: &[Judged], reach: Reach, whole: bool) -> Option<String> {
    written(judged, reach, whole).map(|w| w.text)
}

/// The block a turn reads before its view for skills `judged`, as the model reaches the others
/// (`reach`), with what each skill in it weighs. `whole`: the present ones whole; else (a model
/// whose context cannot hold them beside its view, docs/MEMORY.md §7) named apart, as applying
/// here, where a way to load them reaches the model, and left out where none does. None: nothing
/// to say.
pub(crate) fn written(judged: &[Judged], reach: Reach, whole: bool) -> Option<Written> {
    let present = || judged.iter().filter(|j| j.state == State::Present);
    let offered = || judged.iter().filter(|j| j.state == State::Offered);
    let given = || present().filter(|_| whole);
    let tool = reach == Reach::Tool;
    // Present ones not given whole apply here all the same: named apart from the offered ones.
    let applying = || present().filter(|_| !whole && tool);
    let listed = || offered().filter(|_| tool);
    // The agent lists them itself: a1pa's prompt takes the place of the one that told it to load
    // a matching skill, so the block says it (a small model never loaded one otherwise; the
    // user's choice).
    let agent = reach == Reach::Agent;
    let agent_applying = agent && !whole && present().next().is_some();
    let pointing = agent && offered().next().is_some();
    if given().next().is_none()
        && applying().next().is_none()
        && listed().next().is_none()
        && !agent_applying
        && !pointing
    {
        return None;
    }
    // Allocated: the block, owned by the call (a few kilobytes, the same each turn), and a weight
    // a skill in it (a few).
    let mut out = String::from("Skills: instructions for kinds of tasks.");
    let mut each: Vec<SkillShare> = Vec::new();
    if given().next().is_some() {
        out.push_str(" Follow each one given whole below in every task it applies to.");
    }
    if applying().next().is_some() {
        out.push_str(
            " Those listed as applying here: load each with the skill tool before you answer, then follow it.",
        );
    }
    if listed().next().is_some() {
        out.push_str(
            " Those listed by name and description: when a task matches one, load it with the skill tool first, then follow it.",
        );
    }
    if agent_applying {
        // Allocated: the names, once per block.
        let names: Vec<&str> = present().map(|j| j.skill.name.as_str()).collect();
        each.extend(names.iter().map(|n| SkillShare {
            // Owned: the name, sent with the turn's spread.
            name: (*n).to_string(),
            bytes: n.len() as u64 + 2,
            tokens: 0,
            whole: false,
        }));
        out.push_str(" Your skill tool lists skills that apply here: load ");
        out.push_str(&names.join(", "));
        out.push_str(" before you answer, then follow them.");
    }
    if pointing {
        out.push_str(match given().next().is_some() || agent_applying {
            true => " Your skill tool lists more skills by name and description: when the task at hand matches one, load it first, then follow it.",
            false => " Your skill tool lists skills by name and description: when the task at hand matches one, load it first, then follow it.",
        });
    }
    for j in given() {
        let from = out.len();
        out.push_str("\n\n<skill name=\"");
        out.push_str(&j.skill.name);
        out.push_str("\">\n");
        out.push_str(body(&j.skill.text));
        out.push_str("\n</skill>");
        each.push(SkillShare {
            // Cloned: the name, sent with the turn's spread.
            name: j.skill.name.clone(),
            bytes: (out.len() - from) as u64,
            tokens: 0,
            whole: true,
        });
    }
    section(&mut out, &mut each, "Applying here:", applying());
    section(&mut out, &mut each, "Listed skills:", listed());
    // Apart from what follows it (the view), on a connector that joins the blocks end to end.
    out.push_str("\n\n");
    Some(Written { text: out, each })
}

/// A list of skills by name and description under `title`, if it holds any, each weighed.
fn section<'a>(
    out: &mut String,
    each: &mut Vec<SkillShare>,
    title: &str,
    list: impl Iterator<Item = &'a Judged>,
) {
    let mut list = list.peekable();
    if list.peek().is_none() {
        return;
    }
    out.push_str("\n\n");
    out.push_str(title);
    for j in list {
        let from = out.len();
        out.push_str("\n- ");
        out.push_str(&j.skill.name);
        out.push_str(": ");
        out.push_str(j.skill.description.trim());
        each.push(SkillShare {
            // Cloned: the name, sent with the turn's spread.
            name: j.skill.name.clone(),
            bytes: (out.len() - from) as u64,
            tokens: 0,
            whole: false,
        });
    }
}

/// What the tool answers for `input` among skills `judged`: the skill's body, or how to call it.
pub(crate) fn load(judged: &[Judged], input: &Value) -> String {
    let name = input
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let found = judged
        .iter()
        .find(|j| j.state != State::Absent && j.skill.name.eq_ignore_ascii_case(name));
    match found {
        // Allocated: the answer, owned by the tool's result.
        Some(j) => format!(
            "<skill name=\"{}\">\n{}\n</skill>",
            j.skill.name,
            body(&j.skill.text)
        ),
        None => {
            // Allocated: the names the model may ask for, once per misuse.
            let names: Vec<&str> = judged
                .iter()
                .filter(|j| j.state != State::Absent)
                .map(|j| j.skill.name.as_str())
                .collect();
            match names.is_empty() {
                true => format!("No skill {name:?}: none is listed here."),
                false => format!("No skill {name:?}. The skills are: {}.", names.join(", ")),
            }
        }
    }
}

/// What a turn of a conversation reads of the skills, read before its call, off the async runtime
/// (the user's skills folder and the conversation's folders on the disk): the skills judged for
/// it, and the folder of a1pa's plugin its coding agent loads.
#[derive(Default)]
pub(crate) struct ForTurn {
    pub judged: Vec<Judged>,
    pub plugin: Option<std::path::PathBuf>,
}

impl Inner {
    /// What the next turn of conversation `id` reads of the skills (`ForTurn`), on the blocking
    /// pool; `plugin`: its call goes to an account's coding agent, whose plugin folder is written
    /// (`skills::materialize`). A read that cannot finish reads as no skill (said in the log).
    pub(crate) async fn turn_skills(self: &Arc<Self>, id: &str, plugin: bool) -> ForTurn {
        // Read before every call: the copy the conversation works in is there first.
        self.copy_ready(id).await;
        // Shared with the read, which runs on the blocking pool; the id copied for it.
        let (inner, id) = (Arc::clone(self), id.to_string());
        let read = tokio::task::spawn_blocking(move || {
            let (_, judged) = inner.skills_of(Some(&id), false);
            let plugin = plugin.then(|| inner.plugin_of(&judged)).flatten();
            ForTurn { judged, plugin }
        });
        read.await.unwrap_or_else(|e| {
            tracing::warn!("skills of a turn: {e}");
            ForTurn::default()
        })
    }

    /// The skills a call of conversation `id` on `pick` reads (`turn_skills`): an account's
    /// coding agent (a CLI in the conversation's folders) gets a1pa's plugin written for it. A
    /// Stop works at once: a call stopped before it starts needs none.
    pub(crate) async fn skills_for_call(
        self: &Arc<Self>,
        id: &str,
        pick: &alpaa_core::Pick,
        provider: &dyn alpaa_core::Provider,
        halt: &tokio_util::sync::CancellationToken,
    ) -> ForTurn {
        let in_folders = self
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| !m.folders.is_empty());
        let plugin = !provider.modes(&pick.model).is_empty()
            && in_folders
            && self
                .config
                .read()
                .connector(&pick.connector)
                .is_some_and(|c| c.kind.is_account());
        tokio::select! {
            skills = self.turn_skills(id, plugin) => skills,
            () = halt.cancelled() => ForTurn::default(),
        }
    }

    /// What the `skill` tool answers in conversation `id`, read on the blocking pool.
    pub(crate) async fn skill_tool(self: &Arc<Self>, id: &str, input: Value) -> String {
        // Shared with the read, which runs on the blocking pool; the id copied for it.
        let (inner, id) = (Arc::clone(self), id.to_string());
        let read = tokio::task::spawn_blocking(move || {
            let (_, judged) = inner.skills_of(Some(&id), false);
            load(&judged, &input)
        });
        read.await.unwrap_or_else(|e| {
            tracing::warn!("the skill tool: {e}");
            // Owned: the tool's answer.
            "No skill could be read now.".to_string()
        })
    }
}

#[cfg(test)]
mod tests;
