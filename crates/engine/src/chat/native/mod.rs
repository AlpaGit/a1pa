//! Resume the provider's session or replay recent messages. Both use recall for the journal.
pub(crate) mod api;
mod handoff;
pub(crate) mod recall;

#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;

use alpaa_core::{Ask, Block, End, Native, Past, Pick, Provider};
use parking_lot::Mutex;

pub(crate) use handoff::{HANDOFF, HANDOFF_MAX, Reader, handoff};

use super::{Chat, Range};
use crate::Inner;
use crate::conversations::Session;
use crate::skills::turn::Reach;
use crate::tools::MemoryTools;

/// What a turn hands its connector, and what it learns back.
pub(crate) struct Context {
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

/// The call of a turn, for the messages `msgs` (the first ones waiting),
/// and what the turn reads back of it once it ends, with the skills read for it before
/// (`skills`, off the async runtime).
#[allow(clippy::too_many_arguments)]
pub(super) async fn ask(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    provider: &Arc<dyn Provider>,
    msgs: &[Range],
    reader: &mut crate::attach::Reader,
    skills: crate::skills::turn::ForTurn,
    prepared: Option<&crate::coding::PreparedFolders>,
) -> (Ask, Arc<Context>, Vec<crate::context::SkillShare>) {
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
    // The goal tool in our API loop.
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
    let (context, text) = if provider.sessions() {
        // The accounts' own sessions in the store they share, before any session is kept.
        inner.sessions_joined().await;
        let session = resumable(inner, &chat.id, pick, &folder, provider.forks());
        let budget = inner.config.read().handoff();
        let (resume, from, fork) = match session {
            Some((s, fork)) => (Some(s.id), s.upto, fork),
            None => (None, 0, false),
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
        let context = Context {
            native: Some(Native {
                resume,
                command,
                fork,
            }),
            past: Vec::new(),
            told: Mutex::new(None),
            // Cloned: kept with the turn, to keep the session it runs on.
            connector: pick.connector.clone(),
            folder,
        };
        // Allocated: the one block the session is sent, the handoff (if any) before the news.
        (context, before + &news)
    } else {
        let past = api::past(inner, chat, provider.caps(&pick.model).context, first);
        let context = Context {
            native: None,
            past,
            told: Mutex::new(None),
            // Cloned: kept with the turn, as above.
            connector: pick.connector.clone(),
            folder,
        };
        chat.st.lock().agents_told = cut_told;
        (context, with_goal(news))
    };
    // Nothing of its request waits in a cache: a new session, or a long rest.
    let cold = match &context.native {
        Some(native) => native.resume.is_none(),
        None => context.past.is_empty(),
    } || rested(chat, first);
    inner.offer_late(&chat.id, cold);
    let mcp = account
        .then(|| crate::mcp::url_for(inner, &chat.id))
        .flatten();
    // A CLI's coding agent that got a1pa's plugin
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
    let python = inner.python_only(&chat.id);
    let loads = !python && if account { mcp.is_some() } else { goal_tool };
    let reach = Reach::of(!python && plugin, loads);
    let python_work = python
        .then(|| inner.work_with_prepared(&chat.id, Some(pick), prepared))
        .flatten();
    let work = python_work
        .as_ref()
        .or_else(|| coding.as_ref().and_then(|c| c.work.as_ref()));
    let mut state = if work.is_some() || python {
        crate::coding::state_with(work, prepared.map_or(&[], |p| p.unavailable.as_slice()))
    } else {
        String::new()
    };
    if python {
        state.push_str("Use only python(code) for execution. Read the project's applicable instructions through Python before working. Use recall(id) to read journal messages.\n");
        state.push_str(inner.python_state(&chat.id));
    }
    if let Some(block) = crate::jobs::still_running(&inner.jobs.left_by_agent(&chat.id)) {
        state.push_str(&block);
    }
    let marks_on = judged.iter().any(|j| {
        j.skill.name == crate::unfinished::SKILL && j.state == crate::skills::State::Present
    });
    if let Some(block) = inner.unfinished_block(&chat.id, marks_on, mcp.is_some()) {
        state.push_str(&block);
    }
    // Shared: the call's tools tell the session; the turn reads it once the call ends.
    let context = Arc::new(context);
    let tools = Arc::new(MemoryTools {
        // Cloned: a memory is a shared handle; the tools answer from it during the call.
        mem: chat.mem.clone(),
        mcp,
        coding,
        context: Arc::clone(&context),
        seen: reader.vision,
        // Cloned: a folder's path, for the tools to name kept files during the call.
        files: inner.files.clone(),
        profile: inner.profile_of(&chat.id, &pick.connector),
        // Shared with the call's tools; the id copied for them.
        goal: goal_tool.then(|| (Arc::clone(inner), chat.id.clone())),
        // Shared with the call's tools; the id copied for them.
        ours: goal_tool.then(|| (Arc::clone(inner), chat.id.clone())),
        web: goal_tool && inner.web_search_offered(&chat.id),
    });
    // Keep commands verbatim. Ordinary turns receive the working folders, kernel
    // and ongoing work relevant to this call, outside the stable system prompt.
    let command = context.native.as_ref().is_some_and(|n| n.command);
    let mut blocks = Vec::new();
    if !command && !state.is_empty() {
        blocks.push(Block::new(state, false));
    }
    blocks.push(Block::new(text, true));
    let window = provider.caps(&pick.model).context;
    let fixed = blocks.iter().map(|b| b.text.len()).sum::<usize>()
        + crate::context::tool_bytes(&alpaa_core::ToolHost::specs(tools.as_ref()));
    let (system, each) = session_system(inner, &judged, reach, window, fixed);
    let ask = Ask {
        // Cloned: the call owns its pick.
        pick: pick.clone(),
        system: system.into(),
        blocks,
        imgs,
        tools: Some(tools),
        foreground: true,
    };
    (ask, context, each)
}

/// Whether the last message before `first` is older than any cache of a request lives for: an hour,
/// the longest a CLI or an API keeps one it is not paid to keep longer.
fn rested(chat: &Chat, first: u64) -> bool {
    const CACHE: i64 = 60 * 60 * 1000;
    let last = first.checked_sub(1).and_then(|at| chat.mem.message(at));
    last.is_none_or(|m| crate::conversations::now_ms() - m.date > CACHE)
}

/// The system prompt a session's call adds to the agent's own (
/// docs/MEMORY.md §9 bis): the user's instructions (allocated: the call owns its prompt), then
/// the skills (`skills`, as `reach` says the model gets the others), the same each turn while
/// they stay the same, taking an eighth of the model's window at most (`fit::capped`). An API
/// reads them with the chat as messages; Claude Code reads its appended prompt again at each call
/// of its session; Codex keeps it with its
/// thread from its start.
// TEMP: Codex's own thread getting the present skills in its developer
// instructions is not checked with the real CLI (waits for: a real trial of Codex, once its
// weekly window allows it).
pub(crate) fn session_system(
    inner: &Inner,
    skills: &[crate::skills::engine::Judged],
    reach: Reach,
    context: u64,
    fixed: usize,
) -> (String, Vec<crate::context::SkillShare>) {
    let mut system: String = inner.config.read().rules.as_str().into();
    // Allocated: each block once per call (a few kilobytes).
    let whole = crate::skills::turn::written(skills, reach, true);
    let named = crate::skills::turn::written(skills, reach, false);
    let lens = [&whole, &named, &None].map(|b| b.as_ref().map_or(0, |w| w.text.len()));
    // Reserve room for the rest of the request and its framing on small models.
    let bytes = context.saturating_mul(crate::chat::fit::TOKEN_BYTES);
    let free = (bytes - bytes / 4).saturating_sub((fixed + system.len() + 64) as u64);
    let chosen = match crate::chat::fit::capped(context, lens, free) {
        crate::chat::fit::Skills::Whole => whole,
        crate::chat::fit::Skills::Named => named,
        crate::chat::fit::Skills::Without => None,
    };
    if let Some(block) = chosen {
        if !system.is_empty() {
            system.push_str("\n\n");
        }
        system.push_str(&block.text);
        return (system, block.each);
    }
    (system, Vec::new())
}

/// The conversation's session, if the turn can go on with it: the same connector (or another
/// that keeps its sessions in the same store: two ChatGPT accounts, two Claude accounts), the
/// same folder; with whether it is the one of the conversation it was forked from, to copy
/// (`forks`: the provider can; else a fork starts a session of its own).
fn resumable(
    inner: &Inner,
    id: &str,
    pick: &Pick,
    folder: &str,
    forks: bool,
) -> Option<(Session, bool)> {
    let convs = inner.convs.lock();
    let meta = convs.get(id)?;
    let sessions = &meta.sessions;
    let session = sessions.session.as_ref()?;
    if sessions.fork && !forks {
        return None;
    }
    // A copy is made now, of the session as it is: one the original went on with past the cut
    // would bring its later words. A fork starts its own then (`fork`).
    let grown = |p: &crate::conversations::Parent| {
        convs.get(&p.id).is_some_and(|o| {
            o.sessions
                .session
                .as_ref()
                .is_some_and(|s| s.id == session.id && s.upto > p.at)
        })
    };
    if sessions.fork && meta.forked.as_ref().is_some_and(grown) {
        return None;
    }
    let shared =
        crate::connect::share_sessions(&inner.config.read(), &session.connector, &pick.connector);
    // Cloned: read out of the conversations' lock, a few dozen bytes once per turn.
    (shared && session.folder == folder).then(|| (session.clone(), sessions.fork))
}

/// Whether a call on the chat as messages (an API) was refused as too long for the model, the
/// first time in a row: the next try goes on a shorter history. A second refusal in a row
/// ends as any refusal does; an answer resets it.
pub(super) fn too_long(chat: &Chat, context: &Context, end: &End) -> bool {
    if context.native.is_some() || context.past.is_empty() {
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

/// Keep the session reported by the provider. Retry once from the journal if it was lost.
pub(super) fn after(inner: &Inner, chat: &Chat, context: &Context) -> bool {
    let told = context.told.lock().take();
    let resumed = context.native.as_ref().is_some_and(|n| n.resume.is_some());
    match told {
        Some(Some(id)) => {
            let session = Session {
                // Cloned: the meta keeps its own.
                connector: context.connector.clone(),
                id,
                upto: chat.mem.count(),
                folder: context.folder.clone(),
            };
            // A fork's copy is its own from now on.
            inner.convs.lock().update(&chat.id, |m| {
                m.sessions.session = Some(session);
                m.sessions.fork = false;
            });
            false
        }
        Some(None) if resumed => {
            tracing::info!(
                "conversation {}: its agent's session is gone; a new one starts",
                chat.id
            );
            inner.convs.lock().update(&chat.id, |m| {
                m.sessions.session = None;
                m.sessions.fork = false;
            });
            true
        }
        _ => false,
    }
}
