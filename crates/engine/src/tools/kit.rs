//! The tools a conversation is offered, made once for the process. What a list holds depends only
//! on a few switches (`Kit`: what the conversation began with, `Meta::prompt`, and the settings
//! that offer a tool), and each tool's definition only on them: a list is made the first time it
//! is asked for, then handed out as it is. The tools stay fixed byte for byte, as the prefix's
//! cache needs (docs/MEMORY.md §6), and no call makes a definition again: a turn's weight, its
//! requests and its tool steps, and the local MCP server's listing, all read the same list.

use std::sync::Arc;

use alpaa_core::ToolSpec;
use parking_lot::Mutex;

/// What a list of tools is made of: the same kit gives the same list. `Copy`: a few switches,
/// kept beside the list it made and compared with the next one asked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kit {
    /// A turn's tools in our loop (`MemoryTools`).
    Turn(Turn),
    /// What the local MCP server lists for a conversation (`mcp::listed`).
    Served(Served),
}

/// A turn's tools in our loop. `Copy`: part of a `Kit`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Turn {
    /// The `goal` tool.
    pub goal: bool,
    /// a1pa's own tools, for a model that takes them in our loop.
    pub ours: Option<Ours>,
}

/// a1pa's own tools on a conversation, each as the conversation began with it and as the
/// settings offer it (the `Inner` method of each says which). `Copy`: part of a `Kit`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ours {
    pub end: bool,
    /// `start_chat` takes `agent`.
    pub agents: bool,
    /// The wake-ups' and the scheduled tasks'.
    pub timed: bool,
    pub ask: bool,
    pub rooms: bool,
    pub worklists: bool,
    /// The words that say what the work lists' tools are not for.
    pub scoped: bool,
    pub user_mcp: bool,
    pub scripts: bool,
    /// `generate_image`, in the words of the `Meta::prompt` its conversation began with.
    pub image: Option<u8>,
    pub browser: bool,
    /// `show_image`.
    pub show: bool,
    /// `discord`.
    pub discord: bool,
    /// `fork_chat`.
    pub fork: bool,
    /// The background commands' (`longrun`).
    pub runs: bool,
    /// `message_chat` takes `when_done`.
    pub done: bool,
    /// `rename_chat`.
    pub rename: bool,
}

/// What the local MCP server lists for a conversation (`mcp::listed` says what each switch
/// is). `Copy`: part of a `Kit`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Served {
    pub bench: bool,
    pub show: bool,
    pub discord: bool,
    pub end: bool,
    pub timed: bool,
    pub images: Option<u8>,
    pub scoped: bool,
    pub agents: bool,
    pub browser: bool,
    pub fork: bool,
    pub runs: bool,
    pub done: bool,
    pub rename: bool,
}

/// Each kit met so far and its list: a handful in a process (a few `Meta::prompt` versions, a
/// few switches), each list a few kilobytes.
static MADE: Mutex<Vec<(Kit, Arc<[ToolSpec]>)>> = Mutex::new(Vec::new());

/// The tools of `kit`, made the first time it is asked.
pub(crate) fn specs(kit: Kit) -> Arc<[ToolSpec]> {
    let mut made = MADE.lock();
    if let Some((_, list)) = made.iter().find(|(k, _)| *k == kit) {
        // Shared: the list made once, handed to the call as it is.
        return Arc::clone(list);
    }
    let new = match kit {
        Kit::Turn(turn) => of_turn(turn),
        Kit::Served(served) => of_server(served),
    };
    // Allocated once per kit for the process, then shared by every call that asks for it.
    let list: Arc<[ToolSpec]> = new.into();
    made.push((kit, Arc::clone(&list)));
    list
}

/// A turn's list, in a fixed order: the same bytes in every prefix.
fn of_turn(kit: Turn) -> Vec<ToolSpec> {
    let mut specs = super::specs();
    if kit.goal {
        specs.push(crate::goal::prompt::spec());
    }
    if let Some(o) = kit.ours {
        specs.push(crate::skills::turn::spec());
        specs.extend(crate::subchats::prompt::specs_with_end(
            o.agents, o.end, o.done,
        ));
        // Only for a conversation that began with them: one that began before keeps its tools.
        if o.timed {
            specs.extend(crate::wake::prompt::specs());
            specs.extend(crate::schedules::prompt::specs());
        }
        if o.ask {
            specs.push(crate::questions::prompt::spec());
        }
        if o.rooms {
            specs.extend(crate::rooms::prompt::specs());
        }
        if o.worklists {
            specs.extend(crate::worklists::prompt::specs(o.scoped));
        }
        if o.user_mcp {
            specs.extend(crate::user_mcp::specs());
        }
        if o.scripts {
            specs.extend(crate::scripts::prompt::specs());
        }
        if let Some(began) = o.image {
            specs.push(crate::image_gen::spec(began));
        }
        if o.browser {
            specs.extend(crate::browser::tools::specs());
        }
        if o.show {
            specs.push(crate::show_image::spec());
        }
        // Last: a conversation that began before keeps every byte of its list.
        if o.discord {
            specs.push(crate::discord::spec());
        }
        if o.fork {
            specs.push(crate::subchats::prompt::fork_spec());
        }
        if o.runs {
            specs.extend(crate::longrun::prompt::specs());
        }
        if o.rename {
            specs.push(crate::subchats::prompt::rename_spec());
        }
    }
    specs
}

/// The local MCP server's list, in a fixed order.
fn of_server(kit: Served) -> Vec<ToolSpec> {
    let mut specs = super::specs();
    specs.push(crate::goal::prompt::spec());
    specs.push(crate::skills::turn::spec());
    specs.extend(crate::subchats::prompt::specs_with_end(
        kit.agents, kit.end, kit.done,
    ));
    specs.extend(crate::wake::prompt::specs());
    specs.push(crate::questions::prompt::spec());
    specs.extend(crate::rooms::prompt::specs());
    specs.extend(crate::worklists::prompt::specs(kit.scoped));
    specs.extend(crate::scripts::prompt::specs());
    // The TEMP markers of the chat's folders, a CLI's or an agent's only (`unfinished`).
    specs.push(crate::unfinished::spec());
    if kit.timed {
        specs.extend(crate::schedules::prompt::specs());
    }
    // Images made by a connector of the user's, while one makes them (`image_gen`).
    if let Some(began) = kit.images {
        specs.push(crate::image_gen::spec(began));
    }
    // The browser built in, for a chat that began with its tools.
    if kit.browser {
        specs.extend(crate::browser::tools::specs());
    }
    if kit.bench {
        specs.extend(crate::bench::tools::specs());
    }
    if kit.show {
        specs.push(crate::show_image::spec());
    }
    // Read-only Discord bridge, last: a conversation that began before keeps its list whole.
    if kit.discord {
        specs.push(crate::discord::spec());
    }
    // After every tool a conversation that began before had: its list stays whole.
    if kit.fork {
        specs.push(crate::subchats::prompt::fork_spec());
    }
    if kit.runs {
        specs.extend(crate::longrun::prompt::specs());
    }
    if kit.rename {
        specs.push(crate::subchats::prompt::rename_spec());
    }
    specs
}
