//! The tools a conversation's agent uses to start, write to, read and stop other conversations
//! (`prompt::specs`): the same handlers for the local MCP server (a CLI's agent) and for our loop
//! (an API's turns). A misuse answers how to call the tool, never an error the model can't act on.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use alpaa_core::{Mode, Pick, ToolSpec};
use serde_json::Value;

use super::prompt::{self, LIST, MESSAGE, MODELS, READ, START, STOP};
use crate::Inner;
use crate::connect::Offering;

/// What `start_chat`'s `agent` names.
struct Named {
    /// What the child runs on.
    pick: Pick,
    /// Its mode; None: the caller's.
    mode: Option<Mode>,
    /// Whether a preset named it: a model passed beside keeps of it what `Inner::beside` keeps.
    preset: bool,
}

/// A child as `Inner::start_child` made it.
pub(crate) struct Launched {
    pub(crate) id: String,
    title: String,
    /// What it runs on.
    connector: String,
    model: String,
    /// a1pa took another account of the provider than the one asked (`switch::started`).
    other_account: bool,
    /// The user's permanent model redirect chose this account and model (`redirect`).
    redirected: bool,
}

impl Launched {
    /// What its parent is told.
    pub(crate) fn said(&self) -> String {
        // Allocated by `prompt::started`: the answer, once per call; the note grows it once.
        let mut said = prompt::started(&self.id, &self.title, &self.connector, &self.model);
        if self.redirected {
            said.push(' ');
            said.push_str(prompt::REDIRECTED);
        } else if self.other_account {
            said.push(' ');
            said.push_str(prompt::ACCOUNT);
        }
        said
    }
}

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
            // The schema with `agent`, read only where it is passed, `fork_chat`'s and
            // `rename_chat`'s.
            .get_or_init(|| {
                let mut specs = prompt::specs_with_end(true, true, true);
                specs.push(prompt::fork_spec());
                specs.push(prompt::rename_spec());
                specs
            })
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
            prompt::FORK => self.fork_chat(caller, &input).await,
            prompt::RENAME => self.rename_chat(caller, &input).await,
            _ => prompt::no_chat(name),
        }
    }

    async fn start_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        match self.start_child(caller, input).await {
            Ok(made) => made.said(),
            Err(said) => said,
        }
    }

    /// A child of conversation `caller`, started as `start_chat` asks (the tool, or a command
    /// line its agent typed, `command_line`); Err: what to answer instead.
    pub(crate) async fn start_child(
        self: &Arc<Self>,
        caller: &str,
        input: &Value,
    ) -> Result<Launched, String> {
        let (Some(title), Some(task)) = (field(input, "title"), field(input, "task")) else {
            return Err(prompt::NEEDS.into());
        };
        // Copied: what the child takes of its parent outlives the list's lock.
        let Some(parent) = self.convs.lock().get(caller).cloned() else {
            return Err(prompt::no_chat(caller));
        };
        let (pick, agent_mode) = self.child_choice(caller, input)?;
        // Plan is for the coordinator; every child starts able to execute.
        let parent_mode = self.mode_of(caller);
        let asked = field(input, "mode").and_then(|m| serde_json::from_value(m.into()).ok());
        let mode = super::launch_mode(parent_mode, asked.or(agent_mode));
        let folders = match input.get("folders").and_then(Value::as_array) {
            Some(list) if !list.is_empty() => {
                // Owned: the meta keeps them.
                let mut folders = Vec::with_capacity(list.len());
                for f in list.iter().filter_map(Value::as_str) {
                    let path = std::path::PathBuf::from(f.trim());
                    if !path.is_absolute() {
                        return Err(prompt::bad_folder(f));
                    }
                    if self.pretend.get().is_none() {
                        crate::coding::ensure_dir("start_chat", &path, None).await;
                    }
                    folders.push(path);
                }
                folders
            }
            _ => parent.folders,
        };
        let context = if input.get("context").and_then(Value::as_bool) == Some(true) {
            self.short_excerpt(caller, &parent.title).await
        } else {
            None
        };
        // Permanent model redirects run first and pin the exact target account; otherwise a1pa
        // chooses among the user's accounts of the requested provider (`switch::started`).
        let first = folders.first().map(std::path::PathBuf::as_path);
        let (pick, redirected, other_account) = match crate::redirect::resolve_inner(self, &pick) {
            Some(target) => (target, true, false),
            None => match crate::chat::switch::started::account(self, &pick, first) {
                Some(other) => (other, false, true),
                None => (pick, false, false),
            },
        };
        // Cloned: the answer names what the child runs on, its meta keeps the pick.
        let (connector, model) = (pick.connector.clone(), pick.model.clone());
        // Its task, in its meta from its first write: a crash never leaves it made without it.
        let text = prompt::task(&parent.title, caller, task, context.as_deref());
        let child = {
            let _launch = self.subchats.launching.lock();
            self.admit_subagent(caller)?;
            let mut convs = self.convs.lock();
            // Owned: the meta keeps its title.
            let m = convs.create(Some(pick), None, title.to_string(), folders);
            convs.update(&m.id, |m| {
                // Owned: the child keeps who started it.
                m.launched_by = Some(caller.to_string());
                // Explicit: a later global default of Plan must not turn this child into a planner.
                m.mode = Some(mode);
                if redirected {
                    // Keeps the user's explicit redirect account until its own threshold.
                    m.by_hand = true;
                }
                m.mail.push(crate::conversations::Mail::new(text));
            });
            m.id
        };
        self.emit_conversations();
        // Its task first, at once: nothing to gather before it.
        super::mail::arm(self, &child, Duration::ZERO);
        Ok(Launched {
            id: child,
            // Owned: the answer names the child.
            title: title.to_string(),
            connector,
            model,
            other_account,
            redirected,
        })
    }

    /// What a child runs on: its parent's pick, with the connector, model and effort the agent
    /// asked for. Err: what to answer instead.
    pub(crate) fn child_pick(&self, caller: &str, input: &Value) -> Result<Pick, String> {
        self.over(
            self.pick_of(caller).ok_or(prompt::NO_CONNECTOR)?,
            input,
            false,
        )
    }

    /// The ready-made agent or the preset `start_chat`'s `agent` names. Ok(None): it names none.
    /// Err: what to answer instead.
    fn named_agent(&self, caller: &str, input: &Value) -> Result<Option<Named>, String> {
        let Some(name) = field(input, "agent") else {
            return Ok(None);
        };
        // Read before the settings' lock: both read the settings.
        let (views, own) = (self.connector_views(), self.pick_of(caller));
        let cfg = self.config.read();
        // A preset as it runs now (a model its connector no longer offers: the one that stands
        // for it there), as a person's run takes it.
        let preset = |p: &crate::presets::Preset| Named {
            pick: self.offered_pick(&cfg, p.pick()),
            mode: p.mode,
            preset: true,
        };
        // A preset of exactly that name first (the user named it so), then a ready-made agent
        // the agents see, then a preset whatever its case.
        if let Some(p) = crate::presets::named(&cfg, name, true) {
            return Ok(Some(preset(p)));
        }
        let ready = crate::ready::Agent::named(name).filter(|a| crate::ready::shown(&cfg, *a));
        if let Some(agent) = ready {
            // Nothing its rule finds can take a call: the caller's own choice, in the agent's
            // mode, what is passed beside still winning.
            return crate::ready::resolve(&cfg, agent, own.as_ref(), &views)
                .or_else(|| own.map(|p| (p, crate::ready::mode_of(&cfg, agent))))
                .map(|(pick, mode)| {
                    Some(Named {
                        pick,
                        mode,
                        preset: false,
                    })
                })
                .ok_or_else(|| prompt::NO_CONNECTOR.into());
        }
        crate::presets::named(&cfg, name, false)
            .map(|p| Some(preset(p)))
            .ok_or_else(|| prompt::unknown_agent(name))
    }

    /// What a child runs on, and the mode of the agent `agent` names (None: its parent's): its
    /// parent's pick, or the named agent's, with the connector, model and effort passed beside.
    fn child_choice(&self, caller: &str, input: &Value) -> Result<(Pick, Option<Mode>), String> {
        let named = match self.named_agent(caller, input)? {
            Some(named) => named,
            None => Named {
                pick: self.pick_of(caller).ok_or(prompt::NO_CONNECTOR)?,
                mode: None,
                preset: false,
            },
        };
        self.over(named.pick, input, named.preset)
            .map(|pick| (pick, named.mode))
    }

    /// `base` with the connector, model and effort passed in `input`; `preset`: whether `base` is
    /// a preset's choice, of which a model passed beside keeps what `Inner::beside` keeps. Err:
    /// what to answer instead.
    fn over(&self, base: Pick, input: &Value, preset: bool) -> Result<Pick, String> {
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
        let own = Pick {
            // Owned: the child's meta keeps its pick.
            connector: connector.to_string(),
            model: model.to_string(),
            effort: field(input, "effort").map(str::to_string),
            speed: None,
        };
        Ok(match preset {
            true => self.beside(base, own),
            false => own,
        })
    }

    /// The same short excerpt of whole messages as an @ mention.
    /// None when the chat is gone or no message fits.
    async fn short_excerpt(self: &Arc<Self>, id: &str, title: &str) -> Option<String> {
        let chat = self.chat(id).await?;
        crate::plus::context::from_journal(&chat.mem, crate::plus::context::Shape::Points, title)
            .map(|taken| taken.text)
    }

    fn message_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let (Some(id), Some(text)) = (field(input, "id"), field(input, "text")) else {
            return prompt::NEEDS_TEXT.into();
        };
        let done = input.get("when_done").and_then(Value::as_bool) == Some(true);
        match self.mail_chat(caller, id, text, done) {
            Ok((title, told)) => prompt::sent(id, &title, told),
            Err(said) => said,
        }
    }

    /// Conversation `caller`'s words `text` to conversation `id`, as `message_chat` sends them
    /// (the tool, or a command line its agent typed): the title of the one written to, and whether
    /// the end of its turn is told to `caller`; Err: what to answer instead.
    ///
    /// Told: a child's always, else that of the turn that takes the message, `id` being at rest.
    /// That wait begins when a call takes it, never before (`asked_in`): a turn opened meanwhile
    /// by something else ends without it. A turn at work is about something else: its agent
    /// answers by a message, unless that turn ends without having read it. An answer to what `id`
    /// asked closes that wait, and asks nothing. `done`: `caller` wants the end of that turn all
    /// the same.
    pub(crate) fn mail_chat(
        self: &Arc<Self>,
        caller: &str,
        id: &str,
        text: &str,
        done: bool,
    ) -> Result<(String, bool), String> {
        if id == caller {
            return Err(prompt::NOT_SELF.into());
        }
        let _launch = self.subchats.launching.lock();
        let (ended, parent, active) = {
            let convs = self.convs.lock();
            convs.get(id).map_or((false, None, false), |m| {
                // Owned: an admission reads the list after this guard is released.
                (m.ended, m.launched_by.clone(), self.subagent_active(m))
            })
        };
        if ended {
            return Err("That chat was ended by its parent. Only a new message from the user can restart it; start a new chat for new work.".into());
        }
        if !active && let Some(parent) = parent {
            self.admit_subagent(&parent)?;
        }
        // Copied: the titles outlive the list's lock.
        let (from_title, to) = {
            let convs = self.convs.lock();
            let Some(from) = convs.get(caller).map(|m| m.title.clone()) else {
                return Err(prompt::no_chat(caller));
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
            if convs.get(id).is_some_and(|m| m.room.is_some()) {
                return Err(prompt::a_room(id));
            }
            let to = convs.get(id).filter(|m| m.trashed.is_none()).map(|m| {
                let child = m.launched_by.as_deref() == Some(caller);
                (m.title.clone(), child, above)
            });
            (from, to)
        };
        let Some((title, child, above)) = to else {
            return Err(prompt::no_chat(id));
        };
        let kin = child || above;
        let answers = self.answered(caller, id);
        let busy = self.in_a_turn(id);
        let (head, told) = if kin {
            let head = if answers {
                prompt::ANSWERS
            } else {
                prompt::WRITES
            };
            (head, child)
        } else if !busy && (done || !answers) {
            (prompt::TOLD, true)
        } else if answers {
            (prompt::ANSWERS, done)
        } else {
            (prompt::ASKS, done)
        };
        // Before it is posted: a turn may take it at once.
        if head == prompt::ASKS {
            self.subchats.asks(id, caller);
        }
        if !self.post_mail(id, prompt::wrote(&from_title, caller, head, text)) {
            return Err(prompt::no_chat(id));
        }
        // The end of the turn at work now.
        if busy && done && !kin {
            self.convs.lock().update(id, |m| m.awaited_by(caller));
        }
        Ok((title, told))
    }

    fn stop_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let Some(id) = field(input, "id") else {
            return prompt::NEEDS_ID.into();
        };
        if input.get("end").and_then(Value::as_bool) == Some(true)
            && self.began(caller) >= crate::conversations::END_CHILD
        {
            return self.end_child(caller, id).map_or_else(
                |why| why,
                |()| "Ended. Only a new message from the user can restart this chat.".into(),
            );
        }
        match self.stop_other(caller, id) {
            Ok(said) => said.into(),
            Err(said) => said.into_owned(),
        }
    }

    /// Conversation `caller` stops conversation `id`'s turn, as `stop_chat` does (the tool, or a
    /// command line its agent typed): what to answer, Err when nothing was stopped.
    pub(crate) fn stop_other(
        self: &Arc<Self>,
        caller: &str,
        id: &str,
    ) -> Result<&'static str, std::borrow::Cow<'static, str>> {
        if id == caller {
            return Err(prompt::NOT_SELF.into());
        }
        if self.convs.lock().get(id).is_none() {
            return Err(prompt::no_chat(id).into());
        }
        // Shared with this call: the conversation's handle, to stop it.
        let chat = self.chats.lock().get(id).map(Arc::clone);
        let Some(chat) = chat.filter(|_| self.at_work(id)) else {
            return Err(prompt::AT_REST.into());
        };
        // Its report says who stopped it, to all but that one (`turn_ended`).
        self.subchats
            .stopped_by
            .lock()
            // Owned: kept until the turn's end reads it.
            .insert(id.to_string(), caller.to_string());
        crate::chat::stop(self, &chat);
        Ok(prompt::STOPPED)
    }
}

/// A string field of a tool's input, trimmed; None: absent or empty.
pub(super) fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
