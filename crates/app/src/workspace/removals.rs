//! The removals the window makes at once and the notice offers to undo (AGENTS.md §3: undo
//! rather than confirm): a conversation to the trash, a connector, a server's model, a wake-up, a
//! preset, a phone.

use gpui::Context;

use super::Workspace;
use super::undoable::Undoable;
use crate::strings as s;

impl Workspace {
    /// Moves a conversation and all its branches to the trash, at once; the notice can undo it.
    pub(super) fn trash_conversation(&mut self, id: String, cx: &mut Context<Self>) {
        let family = self.model.read(cx).family_of(&id);
        let members = family.map(|f| f.members).unwrap_or_else(|| vec![id]);
        self.trash_all(members, s::deleted(), cx);
    }

    pub(super) fn trash_branch(&mut self, id: String, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if model.meta(&id).is_some_and(|m| m.trashed.is_none()) {
            // Owned: Undo and Redo use the single branch, even after the picker is gone.
            self.trash_all(vec![id], s::branch_trashed(), cx);
        }
    }

    /// Moves conversations `members` to the trash, at once, said by `line`; the notice can undo
    /// it.
    pub(super) fn trash_all(
        &mut self,
        mut members: Vec<String>,
        line: &str,
        cx: &mut Context<Self>,
    ) {
        // A rename in progress ends first (its name kept): it may name a conversation leaving.
        self.keep_rename(cx);
        // Shared: the engine's handle, used past the model's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        members.retain(|id| engine.trash(id));
        if !members.is_empty() {
            self.trashed(members, line, cx);
        }
    }

    /// Redo of `trash_all`: each conversation again with exactly the children that went with it
    /// then (`Engine::trash_again`), said and undone the same way.
    pub(super) fn trash_again(
        &mut self,
        went: Vec<(String, Vec<String>)>,
        line: &str,
        cx: &mut Context<Self>,
    ) {
        self.keep_rename(cx);
        // Shared: the engine's handle, used past the model's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        // Allocated: the conversations alone, for the notice that takes them back (a few).
        let members: Vec<_> = went
            .into_iter()
            .filter_map(|(id, with)| engine.trash_again(&id, &with).then_some(id))
            .collect();
        if !members.is_empty() {
            self.trashed(members, line, cx);
        }
    }

    /// Conversations `members` just went to the trash: the panes that showed them close, and the
    /// notice says so with Undo.
    fn trashed(&mut self, members: Vec<String>, line: &str, cx: &mut Context<Self>) {
        // Copied: the id shown, used past the model's borrow.
        let current = self.model.read(cx).current.clone();
        let shown = current.filter(|c| members.contains(c));
        let model = self.model.read(cx);
        // Copied: the branch the next row opens (`family_member`), used past the model's borrow.
        let sibling = shown
            .as_ref()
            .filter(|_| self.has_branches(cx))
            .and_then(|_| {
                self.branch_family.iter().find(|id| {
                    !members.contains(id) && model.meta(id).is_some_and(|m| m.trashed.is_none())
                })
            });
        let next = sibling.cloned().or_else(|| {
            model
                .families()
                .into_iter()
                .find(|f| f.members.iter().all(|m| !members.contains(m)))
                .map(|f| model.family_member(&f).clone())
        });
        // The panes that showed it close; the last one shows the next conversation.
        let panes = self
            .model
            .update(cx, |m, cx| m.went(&members, next.as_deref(), cx));
        let undo = Undoable::Trash {
            ids: members,
            shown,
            panes,
        };
        self.notify(line, Some(undo), cx);
    }

    /// Empties the trash (its page's button, the palette): what it holds now goes for good once
    /// the notice's Undo has passed (AGENTS.md §3.7); meanwhile the page shows it empty.
    pub(super) fn empty_trash(&mut self, cx: &mut Context<Self>) {
        let trash = self.trash.read(cx);
        // Owned: the ids the notice carries until its time is up (what the page shows).
        let ids: Vec<String> = self
            .model
            .read(cx)
            .list
            .iter()
            .filter(|m| m.trashed.is_some() && !trash.is_hidden(&m.id))
            .map(|m| m.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.trash.update(cx, |t, cx| t.hide(&ids, cx));
        let line = match ids.len() {
            1 => s::trash_emptied_one().to_string(),
            n => s::trash_emptied_many().replace("{n}", &n.to_string()),
        };
        self.notify(&line, Some(Undoable::EmptyTrash { ids }), cx);
    }

    /// Every settled conversation to the trash at once (the palette), with Undo.
    pub(super) fn trash_settled(&mut self, cx: &mut Context<Self>) {
        self.keep_rename(cx);
        // Shared: the engine's handle, used past the model's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let ids = engine.trash_settled();
        if ids.is_empty() {
            return;
        }
        let line = match ids.len() {
            1 => s::settled_trashed_one().to_string(),
            n => s::settled_trashed_many().replace("{n}", &n.to_string()),
        };
        self.trashed(ids, &line, cx);
    }

    /// Removes a connector at once; the notice can put it back where it was.
    pub(super) fn remove_connector(&mut self, id: &str, cx: &mut Context<Self>) {
        let engine = self.model.read(cx).engine.clone();
        let removed = engine
            .config()
            .connectors
            .iter()
            .enumerate()
            .find(|(_, c)| c.id == id)
            .map(|(at, c)| (at, c.clone()));
        engine.remove_connector(id);
        if let Some((at, config)) = removed {
            self.notify(
                s::connector_removed(),
                Some(Undoable::Connector {
                    config: Box::new(config),
                    at,
                }),
                cx,
            );
        }
    }

    /// Removes a model from a server at once; the notice can put it back where it was.
    pub(super) fn remove_server_model(
        &mut self,
        connector: &str,
        model: &str,
        cx: &mut Context<Self>,
    ) {
        let engine = self.model.read(cx).engine.clone();
        let mut removed = None;
        engine.set_config(|cfg| {
            let Some(s) = cfg
                .connectors
                .iter_mut()
                .find(|c| c.id == connector)
                .and_then(|c| c.server.as_mut())
            else {
                return;
            };
            if let Some(at) = s.models.iter().position(|m| m.id == model) {
                removed = Some((at, s.models.remove(at)));
            }
        });
        if let Some((at, settings)) = removed {
            // Owned: the notice keeps what it can put back.
            let connector = connector.to_string();
            let undo = Undoable::ServerModel {
                connector,
                settings,
                at,
            };
            self.notify(s::server_model_removed(), Some(undo), cx);
        }
    }

    /// Stops a wake-up of a conversation at once; the notice can bring it back.
    pub(super) fn stop_wake(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let removed = self.model.read(cx).engine.remove_wake(id, name);
        if let Some((at, wake)) = removed {
            let undo = Undoable::Wake {
                // Owned: the notice keeps the conversation it goes back to.
                id: id.to_string(),
                at,
                wake: Box::new(wake),
            };
            self.notify(alpaa_engine::wake::said::wake_stopped(), Some(undo), cx);
        }
    }

    /// Removes a preset at once; the notice can put it back at its place.
    pub(super) fn remove_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let removed = self.model.read(cx).engine.remove_preset(name);
        if let Some((at, preset)) = removed {
            let undo = Undoable::Preset {
                at,
                preset: Box::new(preset),
            };
            self.notify(alpaa_engine::presets::preset_removed(), Some(undo), cx);
        }
    }

    /// Removes a permanent model redirect at once; the notice can put it back at its place.
    pub(super) fn remove_redirect(&mut self, from: &str, cx: &mut Context<Self>) {
        let removed = self.model.read(cx).engine.remove_redirect(from);
        if let Some((at, rule)) = removed {
            let undo = Undoable::Redirect {
                at,
                rule: Box::new(rule),
            };
            self.notify(alpaa_engine::redirect::said::removed(), Some(undo), cx);
        }
    }

    /// Takes ready-made agent `agent` back to a1pa's at once; the notice can put back what the
    /// user had changed of it.
    pub(super) fn ready_back(&mut self, agent: alpaa_engine::ready::Agent, cx: &mut Context<Self>) {
        use alpaa_engine::ready::{self, said};
        let engine = &self.model.read(cx).engine;
        // Its line back to a1pa's, what a newer version wrote in it kept.
        let Some(back) = ready::changed(&engine.config(), agent).map(|c| c.back()) else {
            return;
        };
        if let Some(was) = engine.set_ready_agent(back) {
            let text = said::back_done().replace("{name}", said::name(agent));
            self.notify(&text, Some(Undoable::Ready(Box::new(was))), cx);
        }
    }

    /// Removes a phone at once (its connections close, it is refused from now on); the
    /// notice can let it in again (AGENTS.md §3: undo rather than confirm).
    pub(super) fn remove_phone(&mut self, key: &str, cx: &mut Context<Self>) {
        let removed = self.model.read(cx).engine.remove_phone(key);
        if let Some(phone) = removed {
            self.notify(s::phone_removed(), Some(Undoable::Phone(phone)), cx);
        }
    }
}
