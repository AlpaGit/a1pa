//! The call of a turn with Smart-Compact on (docs/MEMORY.md §7): the system prompt, the view up
//! to where the messages start, the turn's state, then the messages whole.

use std::sync::Arc;

use alpaa_core::{Ask, Block, Pick, Provider, ToolHost};

use super::fit::{IMAGE_TOKENS, Skills, TOKEN_BYTES, fit};
use super::{Chat, HEAD, Range};
use crate::Inner;
use crate::context::{Call, Part, Spread};
use crate::skills::turn::{ForTurn, Reach, written};
use crate::tools::MemoryTools;

pub(crate) use super::fit::view_room;

/// The call for messages `msgs`, whole from `from` on, after the view before `from`, made for
/// what its model reads (`reader`, whose PDFs they take), with the skills read for it before
/// (`skills`, off the async runtime); and where its context goes, weighed (`context`).
#[allow(clippy::too_many_arguments)]
pub(super) fn smart(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    pick: &Pick,
    provider: &Arc<dyn Provider>,
    msgs: &[Range],
    from: u64,
    reader: &mut crate::attach::Reader,
    skills: ForTurn,
) -> (Ask, Spread) {
    let pages = reader.pdf_pages;
    // Allocated: the messages' texts, joined into the turn's block below, and the images and PDFs
    // the call carries.
    let mut texts = Vec::new();
    let mut imgs = Vec::new();
    for &(a, b) in msgs {
        if b > from {
            let (text, ids) = chat.mem.say(a.max(from), b);
            // Their images and PDFs go after the turn's text; a note takes the images' place for
            // a model that reads none (`attach`).
            let say = crate::attach::for_model(&inner.files, text, &ids, reader);
            texts.push(say.text);
            imgs.extend(say.imgs);
        }
    }
    let system = inner.system(&chat.id);
    // Allocated: the turn's block, owned by the call.
    let turn = format!("{HEAD}{}", texts.join("\n\n"));
    let (account, lister) = {
        let cfg = inner.config.read();
        let kind = cfg.connector(&pick.connector).map(|c| c.kind);
        (
            kind.is_some_and(|k| k.is_account() || k == crate::config::ConnectorKind::Agent),
            kind.is_some_and(crate::config::ConnectorKind::is_account),
        )
    };
    // The skills, read before the call off the async runtime: judged for the conversation, and
    // the plugin folder a coding agent loads (moved into its work).
    let ForTurn { judged, plugin } = skills;
    // A CLI's coding agent works in the conversation's folders, in its mode: both are the turn's
    // state, after the view, never in the system prompt (docs/MEMORY.md §6, §7). Whether it has
    // one is the connector's to say (docs/CONNECTORS.md §6.1), never its kind's.
    let offered = provider.modes(&pick.model);
    let coding =
        (!offered.is_empty()).then(|| crate::coding::Coding::of(inner, &chat.id, offered, plugin));
    let work = coding.as_ref().and_then(|c| c.work.as_ref());
    let mcp = if account {
        crate::mcp::url_for(inner, &chat.id)
    } else {
        None
    };
    // The local MCP server lists a1pa's tools to the CLI or the agent: what is weighed of them.
    let served = mcp.is_some();
    // The goal tool: served by the local MCP server to a CLI; in our loop, for a model with
    // tools (a deviation from docs/MEMORY.md §7.1 the user validated on its measures).
    let tools_here = !account && provider.caps(&pick.model).tools;
    let goal_tool = tools_here;
    // The skills, before the view (docs/MEMORY.md §7.4, a deviation the user decided): the same
    // block each turn while they stay the same. A coding agent of Claude Code or Codex that got
    // a1pa's plugin lists the offered ones itself; where no tool to load one reaches the model
    // (no tools, no local MCP server), the present ones only.
    let loads = if account { mcp.is_some() } else { tools_here };
    let reach = Reach::of(lister && work.is_some_and(|w| w.skills().is_some()), loads);
    // The goal, if any, after the turn's state: never in the system prompt (docs/MEMORY.md §6).
    let mut state = crate::coding::state(work);
    if let Some(goal) = inner.goal_block(&chat.id, mcp.is_some() || goal_tool) {
        state.push_str(&goal);
    }
    // The work list item it holds, or the list it coordinates, likewise after the view.
    let listed = mcp.is_some() || (tools_here && inner.worklist_tools_offered(&chat.id));
    if let Some(block) = inner.worklist_block(&chat.id, listed) {
        state.push_str(&block);
    }
    // Shared: the connector holds the tools for the call. A memory is a shared handle, and the
    // store a folder's path, for the tools to read during the call.
    let tools = Arc::new(MemoryTools {
        mem: chat.mem.clone(),
        mcp,
        coding,
        off: None,
        seen: reader.vision,
        // Cloned: a folder's path, for the tools to name kept files during the call.
        files: inner.files.clone(),
        profile: inner.profile_of(&chat.id, &pick.connector),
        // Shared with the call's tools; the id copied for them.
        goal: goal_tool.then(|| (Arc::clone(inner), chat.id.clone())),
        // Shared with the call's tools; the id copied for them.
        ours: tools_here.then(|| (Arc::clone(inner), chat.id.clone())),
    });
    // A model whose context can't hold the view gets a coarser one of the same tree, never an
    // error (docs/MEMORY.md §7); the skills block gives way after it (`fit`). Beside them, all
    // else the request carries: the system prompt, the turn's state and messages, the tools'
    // definitions (allocated: listed once per turn to weigh them), the images and the PDFs'
    // pages, counted at the tokens each takes.
    let tool_bytes = crate::context::tool_bytes(&tools.specs());
    let images = imgs.iter().filter(|i| i.mime != alpaa_core::PDF).count() as u64;
    let pdf_room = (pages - reader.pdf_pages) * crate::attach::PAGE_TOKENS * TOKEN_BYTES;
    let fixed = system.len()
        + state.len()
        + turn.len()
        + tool_bytes
        + (pdf_room + images * IMAGE_TOKENS * TOKEN_BYTES) as usize;
    // Allocated: each block once per turn (a few kilobytes, the same each turn).
    let whole = written(&judged, reach, true);
    let named = written(&judged, reach, false);
    let lens = [&whole, &named, &None].map(|b| b.as_ref().map_or(0, |w| w.text.len()));
    let size = |blocks: &[Block]| blocks.iter().map(|b| b.text.len() as u64).sum::<u64>();
    let full = chat.mem.view(from);
    // The coarser view weighed last, kept for the room it was made for (allocated by the memory:
    // a view's lines, once per room weighed).
    let mut weighed: Option<(u64, Vec<Block>)> = None;
    let context = provider.caps(&pick.model).context;
    let (chosen, room) = fit(context, fixed, lens, size(&full), |room| {
        let within = chat.mem.view_within(from, room);
        let got = size(&within);
        weighed = Some((room, within));
        got
    });
    let mut blocks = match (room, weighed) {
        (None, _) => full,
        (Some(room), Some((at, within))) if at == room => within,
        (Some(room), _) => chat.mem.view_within(from, room),
    };
    // Unmarked: the view's first mark keeps it in its prefix, as a request takes four marks at
    // most and drops the earliest.
    let skills = match chosen {
        Skills::Whole => whole,
        Skills::Named => named,
        Skills::Without => None,
    };
    let attached = (pages - reader.pdf_pages) * crate::attach::PAGE_TOKENS + images * IMAGE_TOKENS;
    let mut spread = Spread::of(Call::Turn, context);
    spread.add(Part::System, system.len());
    spread.add(Part::Skills, skills.as_ref().map_or(0, |w| w.text.len()));
    spread.add(
        Part::Tools,
        if served {
            crate::context::tool_bytes(&crate::mcp::listed(true, inner.timed_tools(&chat.id)))
        } else {
            tool_bytes
        },
    );
    spread.add_view(&blocks);
    spread.add(Part::State, state.len());
    spread.add(Part::Messages, turn.len());
    spread.add_tokens(Part::Files, attached);
    let (skills, each) = skills.map_or((None, Vec::new()), |w| (Some(w.text), w.each));
    spread.skills = each;
    if let Some(skills) = skills {
        blocks.insert(0, Block::new(skills, false));
    }
    blocks.push(Block::new(state, false));
    blocks.push(Block::new(turn, true));
    let ask = Ask {
        // Cloned: the call owns its pick.
        pick: pick.clone(),
        system,
        blocks,
        imgs,
        tools: Some(tools),
        foreground: true,
    };
    (ask, spread)
}
