//! What the notice's Undo puts back, one action at a time (`notice`).

use gpui::{AppContext, Context};

use super::Workspace;
use super::notice::Undoable;

impl Workspace {
    /// Puts back what one action did.
    pub(super) fn undo_one(&mut self, undo: Undoable, cx: &mut Context<Self>) {
        let engine = self.model.read(cx).engine.clone();
        match undo {
            Undoable::Goal { conversation, goal } => {
                engine.goal_restore(&conversation, Some(*goal));
            }
            Undoable::Comment {
                conversation,
                at,
                comment,
            } => self
                .model
                .update(cx, |m, cx| m.put_comment(&conversation, at, *comment, cx)),
            Undoable::Tidied { parent, ids } => engine.untidy(&parent, ids),
            // Off the window's thread: the list's file is written.
            Undoable::Worklist { list, edits } => cx
                .background_spawn(async move {
                    for edit in edits {
                        engine.worklist_edit(&list, edit);
                    }
                })
                .detach(),
            Undoable::Detached { id, from } => engine.reattach(&id, &from),
            Undoable::Keys { action, before } => self.restore_keys(action, before, cx),
            Undoable::Trash { ids, panes, .. } => {
                for id in &ids {
                    engine.restore(id);
                }
                // Their panes back where they were, the last closed first.
                self.model.update(cx, |m, cx| {
                    for closed in panes.into_iter().rev() {
                        m.reopen_pane(closed, cx);
                    }
                });
            }
            Undoable::Import { ids } => self.trash_imported(ids, cx),
            Undoable::Fork { id, from } => self.trash_fork(id, from, cx),
            Undoable::Always(rule) => self.model.update(cx, |m, cx| m.always_undo(*rule, cx)),
            Undoable::Rules(added) => self.model.update(cx, |m, cx| m.tool_rules_undo(added, cx)),
            Undoable::Room(undo) => self.model.update(cx, |m, cx| m.room_undo(*undo, cx)),
            Undoable::Optimize { conversation } => self
                .model
                .update(cx, |m, cx| m.optimize_undo(conversation, false, cx)),
            Undoable::Folder {
                conversation,
                before,
                folder,
                by,
            } => {
                // Back in the list as it is now: what was added meanwhile stays.
                let model = self.model.read(cx);
                let now = model.meta(&conversation).map_or(&[][..], |m| &m.folders);
                let list =
                    alpaa_engine::plus::folders::restored(now, &before, &folder, by.as_deref());
                engine.set_folders(&conversation, list);
                if self.model.read(cx).current.as_deref() == Some(conversation.as_str()) {
                    self.git.update(cx, |g, cx| g.show_folder(folder, cx));
                }
            }
            Undoable::Connector { config, at } => {
                engine.set_config(move |cfg| {
                    cfg.connectors.retain(|c| c.id != config.id);
                    let at = at.min(cfg.connectors.len());
                    cfg.connectors.insert(at, *config);
                });
            }
            Undoable::Preset { at, preset } => engine.put_preset(at, *preset),
            Undoable::Redirect { at, rule } => {
                engine.redirect_change(alpaa_engine::redirect::RedirectChange::Restore {
                    index: at,
                    rule: *rule,
                });
            }
            Undoable::Ready(was) => _ = engine.set_ready_agent(*was),
            Undoable::Schedule { at, schedule } => engine.put_schedule(at, *schedule),
            Undoable::Wake { id, at, wake } => engine.put_wake(&id, at, *wake),
            Undoable::ServerModel {
                connector,
                settings,
                at,
            } => engine.set_config(move |cfg| {
                if let Some(s) = cfg
                    .connectors
                    .iter_mut()
                    .find(|c| c.id == connector)
                    .and_then(|c| c.server.as_mut())
                    && !s.models.iter().any(|m| m.id == settings.id)
                {
                    let at = at.min(s.models.len());
                    s.models.insert(at, settings);
                }
            }),
            Undoable::Git { folder, op } => engine.git(folder, Some(op)),
            Undoable::Stash { at, text } => engine.put_back(at, text),
            Undoable::Edit(left) => {
                // To the pane that shows its conversation, else the active one, which keeps it
                // aside with its conversation.
                let composer = self
                    .panes
                    .iter()
                    .find(|p| self.model.read(cx).pane_conv(p.key) == Some(&left.conversation))
                    .map_or_else(|| self.composer.clone(), |p| p.composer.clone());
                composer.update(cx, |c, cx| c.edit_again(left, cx))
            }
            Undoable::Unpin { id, at } => {
                engine.set_pinned(&id, Some(at));
                self.relist(cx);
            }
            Undoable::Rest {
                id,
                snoozed,
                settled,
            } => {
                engine.set_snoozed(&id, snoozed);
                engine.set_settled(&id, settled);
            }
            Undoable::Hide { connector, model } => engine.hide_model(&connector, &model, false),
            Undoable::Phone(phone) => engine.restore_phone(phone),
            Undoable::File {
                conversation,
                at,
                file,
            } => self.model.update(cx, |m, cx| {
                // Allocated: the draft's list as it will be.
                let mut files = m.files(&conversation).to_vec();
                if !files.contains(&file) {
                    files.insert(at.min(files.len()), file);
                    m.set_files(&conversation, files, cx);
                }
            }),
            Undoable::Side(id) => engine.side_restore(&id),
            Undoable::Project { key, state } => self.set_project_state(key, state, cx),
            Undoable::Entry(entry) => {
                engine.hide_entry(entry, false);
                self.follow_pairing(cx);
            }
            // Taken back before its time was up: no reset is spent.
            Undoable::Reset { .. } => {}
            // Taken back before its time was up: nothing is deleted, the trash shows it again.
            Undoable::EmptyTrash { ids } => self.trash.update(cx, |t, cx| t.show_again(&ids, cx)),
            Undoable::Pane(closed) => self.model.update(cx, |m, cx| m.reopen_pane(closed, cx)),
        }
    }
}
