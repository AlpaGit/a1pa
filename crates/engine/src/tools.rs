//! Journal recall and conversation tools.

use alpaa_core::{
    Answer, Approval, BoxFuture, Decision, JobControl, Mode, Native, Past, Questions, Say,
    ToolHost, ToolSpec, Work, repair_input,
};
use std::sync::Arc;

use alpaa_memory::Memory;
use serde_json::Value;

pub(crate) mod kit;

/// Tools for one conversation.
pub struct MemoryTools {
    pub mem: Memory,
    /// The local MCP server serving these tools, for connectors running their own loop.
    pub mcp: Option<String>,
    /// For a CLI connector: the conversation's folders and mode, its approvals, its cache key
    /// (docs/CONNECTORS.md §6). None: our tools only.
    pub(crate) coding: Option<crate::coding::Coding>,
    /// Native session or replayed API history.
    pub(crate) context: Arc<crate::chat::native::Context>,
    /// Whether other tools may return images to this model.
    pub(crate) seen: bool,
    /// Resolve file names in the journal on this machine.
    pub(crate) files: crate::files::Store,
    /// The agent's own profile the conversation chose on the turn's connector (`profile`).
    pub(crate) profile: Option<String>,
    /// The `goal` tool, on its conversation: in our loop, for a model that takes tools (a CLI
    /// gets it from the local MCP server). None: not offered here.
    pub(crate) goal: Option<(std::sync::Arc<crate::Inner>, String)>,
    /// a1pa's own tools in our loop, on its conversation, for a model with tools: `skill`, and
    /// those that start, write to, read and stop other conversations (`subchats`). A CLI gets
    /// them from the local MCP server. None: not offered here.
    pub(crate) ours: Option<(std::sync::Arc<crate::Inner>, String)>,
    /// The provider's own web search beside them (`ToolHost::web_search`), read once as the call
    /// begins: a change of the setting takes the next call, never the middle of this one.
    pub(crate) web: bool,
}

pub fn specs() -> Vec<ToolSpec> {
    // Owned by the tool kit, built once for each combination.
    vec![crate::chat::native::recall::spec()]
}

fn num(v: &Value, key: &str, default: u64) -> Option<u64> {
    match v.get(key) {
        None | Some(Value::Null) => Some(default),
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Runs a tool: answers its text (a misuse answers how to call it, never an error the model
/// can't act on). An input in the wrong shape is mended against the tool's schema first (the
/// local MCP server's calls come here unmended).
/// What a memory tool answers, the files its messages name where they are on this machine
/// (`files::Store::expand`): the same for our loop and for the local MCP server.
pub(crate) fn answer(
    mem: &Memory,
    files: &crate::files::Store,
    name: &str,
    input: &Value,
) -> String {
    let text = run(mem, name, input);
    match files.expand(&text) {
        std::borrow::Cow::Owned(here) => here,
        std::borrow::Cow::Borrowed(_) => text,
    }
}

pub fn run(mem: &Memory, name: &str, input: &Value) -> String {
    let memory = kit::specs(kit::Kit::Turn(kit::Turn {
        goal: false,
        ours: None,
    }));
    let input = &match memory.iter().find(|s| s.name == name) {
        Some(spec) => repair_input(input.clone(), &spec.schema),
        None => input.clone(),
    };
    match name {
        crate::chat::native::recall::NAME => match num(input, "id", 0) {
            Some(id) => crate::chat::native::recall::recall(mem, id),
            None => "recall takes an integer id.".into(),
        },
        other => format!("No tool {other}: use recall(id) to read messages."),
    }
}

impl MemoryTools {
    fn python_context(&self) -> Option<(&Arc<crate::Inner>, &str)> {
        let (inner, id) = match (&self.coding, &self.ours, &self.goal) {
            (Some(c), _, _) => (&c.inner, c.id.as_str()),
            (_, Some((inner, id)), _) | (_, _, Some((inner, id))) => (inner, id.as_str()),
            _ => return None,
        };
        inner.python_only(id).then_some((inner, id))
    }
    /// What this call's tools are made of, as its conversation stands now.
    fn kit(&self) -> kit::Kit {
        kit::Kit::Turn(kit::Turn {
            goal: self.goal.is_some(),
            ours: self.ours.as_ref().map(|(inner, id)| kit::Ours {
                end: inner.began(id) >= crate::conversations::END_CHILD,
                agents: inner.agent_param(id),
                timed: inner.timed_tools(id),
                ask: inner.ask_tool_offered(id),
                rooms: inner.room_tools_offered(id),
                worklists: inner.worklist_tools_offered(id),
                scoped: inner.scoped_tools(id),
                user_mcp: inner.user_mcp_offered(id),
                scripts: inner.script_tools_offered(id),
                image: inner.image_tool_offered(id).then(|| inner.began(id)),
                browser: inner.browser_tools_offered(id),
                show: inner.show_tool_offered(id),
                discord: inner.discord_tool_offered(id),
                fork: inner.began(id) >= crate::conversations::FORK_TOOL,
                runs: inner.runs_offered(id),
                done: inner.began(id) >= crate::conversations::WHEN_DONE,
                rename: inner.late_offered(id, crate::conversations::RENAME_CHAT),
            }),
        })
    }
}

impl ToolHost for MemoryTools {
    fn python_only(&self) -> bool {
        self.python_context().is_some()
    }
    fn native_subagents(&self) -> bool {
        if self.python_context().is_some() {
            return false;
        }
        self.coding
            .as_ref()
            .is_none_or(|c| c.inner.native_subagents(&c.id))
    }

    fn specs(&self) -> Arc<[ToolSpec]> {
        if self.python_context().is_some() {
            return crate::python::specs();
        }
        kit::specs(self.kit())
    }

    fn call(&self, name: String, input: Value) -> BoxFuture<'static, Say> {
        if let Some((inner, id)) = self.python_context() {
            // Shared with the asynchronous cell, owned id survives this host borrow.
            let (inner, id) = (Arc::clone(inner), id.to_string());
            return Box::pin(async move {
                if name == crate::python::NAME {
                    inner.python_call(&id, &input).await
                } else {
                    Say::text("This conversation offers only python(code).")
                }
            });
        }
        if let Some((inner, id)) = &self.goal
            && name == crate::goal::prompt::NAME
        {
            let text = inner.goal_tool(id, &input);
            return Box::pin(async move {
                Say {
                    text,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && crate::subchats::prompt::is_ours(&name)
        {
            // Shared with the answer, which opens conversations; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move {
                Say {
                    text: inner.subchat_tool(&id, &name, &input).await,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && inner.timed_tools(id)
            && (crate::wake::prompt::is_ours(&name) || crate::schedules::prompt::is_ours(&name))
        {
            // Shared with the answer, which may ensure missing folders off the worker thread.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move {
                let text = match crate::wake::prompt::is_ours(&name) {
                    true => inner.wake_tool(&id, &name, &input),
                    false => inner.schedule_tool(&id, &name, &input).await,
                };
                Say {
                    text,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && name == crate::questions::prompt::NAME
            && inner.ask_tool_offered(id)
        {
            let text = inner.ask_tool(id, &input);
            return Box::pin(async move {
                Say {
                    text,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && crate::longrun::prompt::is_ours(&name)
            && inner.runs_offered(id)
        {
            // Shared with the answer, which starts the command; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move { Say::text(inner.run_tool(&id, &name, &input).await) });
        }
        if let Some((inner, id)) = &self.ours
            && crate::rooms::prompt::is_ours(&name)
            && inner.room_tools_offered(id)
        {
            // Shared with the answer, which opens the room; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move {
                Say {
                    text: inner.room_tool(&id, &name, &input).await,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && crate::worklists::prompt::is_ours(&name)
            && inner.worklist_tools_offered(id)
        {
            // Shared with the answer, which may read the caller's journal; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move {
                Say {
                    text: inner.worklist_tool(&id, &name, &input).await,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && crate::user_mcp::is_ours(&name)
            && inner.user_mcp_offered(id)
        {
            // Copied out of the locks: the servers are read off them, during the call.
            let own = inner.config.read().mcp.clone();
            let folders = inner
                .convs
                .lock()
                .get(id)
                .map(|m| m.folders.clone())
                .unwrap_or_default();
            // Plan where a coding agent's mode applies (a conversation in folders), as the
            // reviewer and the goal's judge read it.
            let read_only = inner.work_of(id).is_some_and(|w| w.mode == Mode::Plan);
            let seen = self.seen;
            // Those of a machine the app pretends, never the user's (`Inner::mcp_places`).
            let places = inner.mcp_places();
            return Box::pin(async move {
                let here = crate::user_mcp::here(own, folders, places, read_only, seen).await;
                crate::user_mcp::run(here, &name, &input).await
            });
        }
        if let Some((inner, id)) = &self.ours
            && name == crate::image_gen::TOOL
            && inner.image_tool_offered(id)
        {
            // Shared with the answer, which asks a provider for the image; the id copied for it.
            let (inner, id, seen) = (std::sync::Arc::clone(inner), id.clone(), self.seen);
            return Box::pin(async move { inner.image_tool(&id, &input, seen).await });
        }
        if let Some((inner, id)) = &self.ours
            && name == crate::show_image::TOOL
            && inner.show_tool_offered(id)
        {
            // Shared with the answer, which keeps the images; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move { inner.show_tool(&id, &input).await });
        }
        if let Some((inner, id)) = &self.ours
            && name == crate::discord::TOOL
            && inner.discord_tool_offered(id)
        {
            // Shared with the answer, which queries the local Discord bridge asynchronously.
            let inner = std::sync::Arc::clone(inner);
            return Box::pin(async move { inner.discord_tool(&input).await });
        }
        if let Some((inner, id)) = &self.ours
            && crate::scripts::prompt::is_ours(&name)
            && inner.script_tools_offered(id)
        {
            // Shared with the answer, which may start a script; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move {
                Say {
                    text: inner.script_tool(&id, &name, &input).await,
                    imgs: Vec::new(),
                }
            });
        }
        if let Some((inner, id)) = &self.ours
            && crate::browser::tools::is_ours(&name)
            && inner.browser_tools_offered(id)
        {
            // Shared with the answer, which drives the browser; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move { inner.browser_answer(&id, &name, &input).await });
        }
        if let Some((inner, id)) = &self.ours
            && name == crate::skills::turn::NAME
        {
            // Shared with the answer, read off the async runtime; the id copied for it.
            let (inner, id) = (std::sync::Arc::clone(inner), id.clone());
            return Box::pin(async move {
                Say {
                    text: inner.skill_tool(&id, input).await,
                    imgs: Vec::new(),
                }
            });
        }
        let text = answer(&self.mem, &self.files, &name, &input);
        Box::pin(async move { Say::text(text) })
    }

    fn mcp_url(&self) -> Option<String> {
        self.mcp.clone()
    }

    fn web_search(&self) -> bool {
        self.python_context().is_none() && self.web
    }

    fn work(&self) -> Option<Work> {
        self.coding.as_ref()?.work.clone()
    }

    fn apps_on_desktop(&self) -> bool {
        self.coding
            .as_ref()
            .is_none_or(|c| c.inner.config.read().apps_on_desktop())
    }

    fn approve(&self, approval: Approval) -> BoxFuture<'static, Decision> {
        match &self.coding {
            Some(coding) => coding.approve(approval),
            None => Box::pin(async { Decision::Deny }),
        }
    }

    fn ask_user(&self, questions: Questions) -> BoxFuture<'static, Option<Vec<Answer>>> {
        let host = match (&self.coding, &self.ours) {
            (Some(c), _) => Some((&c.inner, &c.id)),
            (None, Some((inner, id))) => Some((inner, id)),
            (None, None) => None,
        };
        match host {
            Some((inner, id)) => inner.ask_cli(id, questions),
            None => Box::pin(async { None }),
        }
    }

    fn ran_in(&self, mode: Mode) {
        if let Some(c) = &self.coding
            && let Some(work) = &c.work
        {
            c.inner.ran_in(&c.id, work.mode, mode);
        }
    }

    fn native(&self) -> Option<Native> {
        // Cloned: the connector owns what it is handed.
        self.context.native.clone()
    }

    fn session(&self, id: Option<String>) {
        *self.context.told.lock() = Some(id);
    }

    fn past(&self) -> Vec<Past> {
        // Cloned: the connector owns the messages it sends; one call asks once.
        self.context.past.clone()
    }

    fn profile(&self) -> Option<String> {
        // Cloned: the connector owns what it is handed (a short id, once per call).
        self.profile.clone()
    }

    fn jobs(&self, source: u64, jobs: Vec<alpaa_core::Job>, control: Arc<dyn JobControl>) {
        if let Some(c) = &self.coding {
            c.inner.jobs_told(&c.id, source, jobs, control);
        }
    }

    fn job_ended(&self, report: String) {
        if let Some(c) = &self.coding {
            c.inner.post_mail(&c.id, report);
        }
    }

    fn subagent(&self, told: alpaa_core::Subagent) {
        if let Some(c) = &self.coding {
            if let alpaa_core::Subagent::Usage { model, usage, .. } = &told {
                // Owned: the subagent may use another model, on the call's original account.
                let mut pick = c.pick.clone();
                model.clone_into(&mut pick.model);
                // A parent's speed does not establish the speed of a native child or internal call.
                pick.speed = None;
                let micros = c.inner.cost_at(&pick, pick.speed.as_deref(), usage);
                c.inner.count(
                    &pick,
                    pick.speed.as_deref(),
                    *usage,
                    micros,
                    crate::tally::About {
                        conversation: Some(&c.id),
                        purpose: crate::tally::Purpose::Turn,
                    },
                );
                c.inner.save_usage();
                c.inner.emit_connectors();
            }
            c.inner.cli_agent_told(&c.id, told);
        }
    }
}
