//! A turn with Smart-Compact off (docs/MEMORY.md §9 bis): the agent manages its own context.
//!
//! - A provider with sessions of its own (Claude Code, Codex: `Provider::sessions`) goes on with
//!   the conversation's session, resumed each turn, handed only what it has not seen: the new
//!   messages, after any that came while it was away. It compacts itself, asking nothing. One it
//!   cannot resume (another connector, another folder, none yet, or gone) gives way to a new one,
//!   handed a budgeted selection of the chat before it (`handoff`).
//! - A provider without (an API key) is handed the chat as messages, cached as usual, summarized
//!   once as it nears the model's window (`api`).
//! - Both reach the rest of the journal through the recall tool (`recall`).
//!
//! The system prompt is the agent's own, with the user's instructions after it: a1pa's prompt
//! describes a view and its zoom, which a turn with Smart-Compact off has not.

pub(crate) mod api;
mod handoff;
pub(crate) mod idle;
pub(crate) mod recall;

#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;

use alpaa_core::{Ask, Block, End, Native, Past, Pick, Provider};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

pub(crate) use handoff::{HANDOFF, HANDOFF_MAX, Reader, handoff};

use super::{Chat, Range};
use crate::Inner;
use crate::skills::turn::Reach;
use crate::smart::Session;
use crate::tools::MemoryTools;

/// What a turn with Smart-Compact off hands its connector, and what it learns back.
pub(crate) struct Off {
    /// The session to go on with (a provider with sessions); None: the chat as messages.
    pub native: Option<Native>,
    /// The chat so far, for a provider without sessions.
    pub past: Vec<Past>,
    /// What the provider told of the session: `Some(Some(id))` it ran on `id`, `Some(None)` the
    /// session to resume is gone.
    pub told: Mutex<Option<Option<String>>>,
    pub connector: String,
    /// The folder the session works in (empty: a chat's).
    pub folder: String,
}

/// The call of a turn with Smart-Compact off, for the messages `msgs` (the first ones waiting),
/// and what the turn reads back of it once it ends, with the skills read for it before
/// (`skills`, off the async runtime). A summary that fails (an API chat nearing its window) ends
/// the turn as its call would.
#[allow(clippy::too_many_arguments)]
pub(super) async fn ask(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    provider: &Arc<dyn Provider>,
    msgs: &[Range],
    reader: &mut crate::attach::Reader,
    halt: &CancellationToken,
    skills: crate::skills::turn::ForTurn,
    prepared: Option<&crate::coding::PreparedFolders>,
) -> Result<(Ask, Arc<Off>), End> {
    let first = msgs.first().map_or(chat.mem.count(), |m| m.0);
    // Allocated: the new messages' text, as the session is sent it, and their images (or a
    // note in their place for a model that reads none, `attach`).
    let mut imgs = Vec::new();
    let news: Vec<String> = msgs
        .iter()
        .map(|&(a, b)| {
            let (text, ids) = chat.mem.say(a, b);
            let say = crate::attach::for_model(&inner.files, text, &ids, reader);
            imgs.extend(say.imgs);
            say.text
        })
        .collect();
    let news = news.join("\n\n");
    let account = inner
        .config
        .read()
        .connector(&pick.connector)
        .is_some_and(|c| c.kind.is_account() || c.kind == crate::config::ConnectorKind::Agent);
    // The goal tool, as with Smart-Compact on (`ask::smart`).
    let goal_tool = !account && provider.caps(&pick.model).tools;
    // The goal, if any, before the new messages: the session reads it each turn, after any
    // compaction of its own; never logged. Not before a command of the CLI sent alone (it would
    // be read as words): that call is the command's.
    let goal = inner.goal_block(&chat.id, account || goal_tool);
    // The work list item it holds, or the list it coordinates, with the goal (`worklists`).
    let listed = account || (goal_tool && inner.worklist_tools_offered(&chat.id));
    let goal = match (goal, inner.worklist_block(&chat.id, listed)) {
        // Allocated: both blocks, once per turn.
        (Some(g), Some(w)) => Some(format!("{g}{w}")),
        (g, w) => g.or(w),
    };
    // The CLI's own subagents a usage limit cut in the last turn, with them (`cli_agents`).
    let cut = crate::cli_agents::cut_block(&chat.st.lock().agents_cut);
    let cut_told = cut.is_some();
    let goal = match (goal, cut) {
        // Allocated: both blocks, once per turn while some were cut.
        (Some(g), Some(c)) => Some(format!("{g}{c}")),
        (g, c) => g.or(c),
    };
    let with_goal = |news: String| match &goal {
        // Allocated: the goal, then the messages, as the session is sent them.
        Some(goal) => format!("{goal}{news}"),
        None => news,
    };
    // The skills read before the call: judged, and the plugin folder moved into the work.
    let crate::skills::turn::ForTurn { judged, plugin } = skills;
    let offered = provider.modes(&pick.model);
    let coding = (!offered.is_empty())
        .then(|| crate::coding::Coding::of(inner, &chat.id, pick, offered, plugin, prepared));
    // Allocated: the folder as the session is kept with it (empty: a chat, no folder).
    let folder = coding
        .as_ref()
        .and_then(|c| c.work.as_ref())
        .map(|w| w.cwd().display().to_string())
        .unwrap_or_default();
    let (off, text) = if provider.sessions() {
        // The accounts' own sessions in the store they share, before any session is kept.
        inner.sessions_joined().await;
        let session = resumable(inner, &chat.id, pick, &folder);
        let budget = inner.config.read().handoff();
        let (resume, from) = match session {
            Some(s) => (Some(s.id), s.upto),
            None => (None, 0),
        };
        let reader = handoff::Reader::Session {
            resumed: resume.is_some(),
        };
        let before = handoff::handoff(&chat.mem, from, first, budget, reader);
        // The files earlier messages name, where they are on this machine, as the news name
        // theirs (`attach::for_model`).
        let before = match inner.files.expand(&before) {
            std::borrow::Cow::Owned(here) => here,
            std::borrow::Cow::Borrowed(_) => before,
        };
        // A command of the CLI, sent alone on the session: as typed, the CLI runs it.
        let command = before.is_empty() && inner.command_now(&chat.id, &news, first);
        let news = if command { news } else { with_goal(news) };
        // The cut subagents go with the messages, never with a command alone.
        chat.st.lock().agents_told = cut_told && !command;
        let off = Off {
            native: Some(Native { resume, command }),
            past: Vec::new(),
            told: Mutex::new(None),
            // Cloned: kept with the turn, to keep the session it runs on.
            connector: pick.connector.clone(),
            folder,
        };
        // Allocated: the one block the session is sent, the handoff (if any) before the news.
        (off, before + &news)
    } else {
        let past = api::past(inner, chat, pick, provider, first, halt).await?;
        let off = Off {
            native: None,
            past,
            told: Mutex::new(None),
            // Cloned: kept with the turn, as above.
            connector: pick.connector.clone(),
            folder,
        };
        chat.st.lock().agents_told = cut_told;
        (off, with_goal(news))
    };
    let mcp = account
        .then(|| crate::mcp::url_for(inner, &chat.id))
        .flatten();
    // As a turn with Smart-Compact on (`ask::smart`): a CLI's coding agent that got a1pa's plugin
    // lists the offered skills itself, and where no tool to load one reaches the model, the
    // present ones go alone.
    let lister = inner
        .config
        .read()
        .connector(&pick.connector)
        .is_some_and(|c| c.kind.loads_plugin());
    let plugin = lister
        && coding
            .as_ref()
            .and_then(|c| c.work.as_ref())
            .is_some_and(|w| w.skills().is_some());
    let loads = if account { mcp.is_some() } else { goal_tool };
    let reach = Reach::of(plugin, loads);
    let system = session_system(inner, &judged, reach, provider.caps(&pick.model).context);
    // Shared: the call's tools tell the session; the turn reads it once the call ends.
    let off = Arc::new(off);
    let tools = Arc::new(MemoryTools {
        // Cloned: a memory is a shared handle; the tools answer from it during the call.
        mem: chat.mem.clone(),
        mcp,
        coding,
        off: Some(Arc::clone(&off)),
        seen: reader.vision,
        // Cloned: a folder's path, for the tools to name kept files during the call.
        files: inner.files.clone(),
        profile: inner.profile_of(&chat.id, &pick.connector),
        // Shared with the call's tools; the id copied for them.
        goal: goal_tool.then(|| (Arc::clone(inner), chat.id.clone())),
        // Shared with the call's tools; the id copied for them.
        ours: goal_tool.then(|| (Arc::clone(inner), chat.id.clone())),
        web: goal_tool && inner.web_search_offered(&chat.id),
        thread: None,
    });
    let ask = Ask {
        // Cloned: the call owns its pick.
        pick: pick.clone(),
        system: system.into(),
        blocks: vec![Block::new(text, true)],
        imgs,
        tools: Some(tools),
        foreground: true,
    };
    Ok((ask, off))
}

/// The system prompt a session's call adds to the agent's own (Smart-Compact off,
/// docs/MEMORY.md §9 bis): the user's instructions (allocated: the call owns its prompt), then
/// the skills (`skills`, as `reach` says the model gets the others), the same each turn while
/// they stay the same, taking an eighth of the model's window at most (`fit::capped`). An API
/// reads them with the chat as messages; Claude Code reads its appended prompt again at each call
/// of its session (its `/compact` at rest too, which reads their cache); Codex keeps it with its
/// thread from its start.
// TEMP: Codex's own thread with Smart-Compact off getting the present skills in its developer
// instructions is not checked with the real CLI (waits for: a real trial of Codex, once its
// weekly window allows it).
pub(crate) fn session_system(
    inner: &Inner,
    skills: &[crate::skills::engine::Judged],
    reach: Reach,
    context: u64,
) -> String {
    let mut system: String = inner.config.read().rules.as_str().into();
    // Allocated: each block once per call (a few kilobytes).
    let whole = crate::skills::turn::block(skills, reach, true);
    let named = crate::skills::turn::block(skills, reach, false);
    let lens = [&whole, &named, &None].map(|b| b.as_ref().map_or(0, String::len));
    let chosen = match crate::chat::fit::capped(context, lens) {
        crate::chat::fit::Skills::Whole => whole,
        crate::chat::fit::Skills::Named => named,
        crate::chat::fit::Skills::Without => None,
    };
    if let Some(block) = chosen {
        if !system.is_empty() {
            system.push_str("\n\n");
        }
        system.push_str(&block);
    }
    system
}

/// The conversation's session, if the turn can go on with it: the same connector (or another
/// that keeps its sessions in the same store: two ChatGPT accounts, two Claude accounts), the
/// same folder.
fn resumable(inner: &Inner, id: &str, pick: &Pick, folder: &str) -> Option<Session> {
    let convs = inner.convs.lock();
    let session = convs.get(id)?.smart.session.as_ref()?;
    let shared =
        crate::connect::share_sessions(&inner.config.read(), &session.connector, &pick.connector);
    // Cloned: read out of the conversations' lock, a few dozen bytes once per turn.
    (shared && session.folder == folder).then(|| session.clone())
}

/// Whether a call on the chat as messages (an API) was refused as too long for the model, the
/// first time in a row: the next try goes on a summary made at once. A second refusal in a row
/// ends as any refusal does; an answer resets it.
pub(super) fn too_long(chat: &Chat, off: &Off, end: &End) -> bool {
    if off.native.is_some() {
        return false;
    }
    let mut st = chat.st.lock();
    if end.ok {
        st.shrunk = false;
        return false;
    }
    let first = !std::mem::take(&mut st.shrunk);
    let shrink = first && alpaa_connectors::too_long(&end.text);
    st.shrink = shrink;
    shrink
}

/// What a call with Smart-Compact off told of its session, kept with the conversation (unless
/// Smart-Compact came back on meanwhile: the session goes with it); true if the session it was
/// to resume is gone (the turn goes again at once, on a new session).
pub(super) fn after(inner: &Inner, chat: &Chat, off: &Off) -> bool {
    let told = off.told.lock().take();
    let resumed = off.native.as_ref().is_some_and(|n| n.resume.is_some());
    match told {
        Some(Some(_)) if inner.compacts(&chat.id) => false,
        Some(Some(id)) => {
            let session = Session {
                // Cloned: the meta keeps its own.
                connector: off.connector.clone(),
                id,
                upto: chat.mem.count(),
                folder: off.folder.clone(),
            };
            inner
                .convs
                .lock()
                .update(&chat.id, |m| m.smart.session = Some(session));
            false
        }
        Some(None) if resumed => {
            tracing::info!(
                "conversation {}: its agent's session is gone; a new one starts",
                chat.id
            );
            inner
                .convs
                .lock()
                .update(&chat.id, |m| m.smart.session = None);
            true
        }
        _ => false,
    }
}
