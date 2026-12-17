//! Redo (Cmd/Ctrl+Shift+Z, Ctrl+Y outside a field): what Undo took back, done again, the group
//! undone last first, as everywhere on Windows. An action done again goes through the notice as
//! the first time, Undo offered again (AGENTS.md §3.7).
//!
//! What cannot be done again by the same gesture ends the chain: a git action, a change of a
//! work list or of the keys file, a rule or an answer written in a file, a room, a reset, an
//! optimizing work, an edit left, a draft put aside, a review comment, a goal, a folder, an
//! import, a ready-made agent or a phone. A group undone before it would come back out of order,
//! so nothing undone before it is offered again. A new undoable action ends the chain too, and so
//! does a change since the undo to what Redo would act on (`redo_guard`).

use std::path::PathBuf;

use alpaa_engine::config::{ConnectorConfig, ServerModelSettings};
use alpaa_engine::conversations::Attachment;
use alpaa_engine::presets::Preset;
use alpaa_engine::wake::Wake;
use gpui::{Context, SharedString, Window};

use super::Workspace;
use super::redo_guard::Seen;
use super::undoable::Undoable;

/// What a rest gesture changed, from `before` to `after` (when snoozed until, whether settled):
/// each field it changed, as it left it; None for one it left alone.
fn rest_changes(
    before: (Option<i64>, bool),
    after: (Option<i64>, bool),
) -> (Option<Option<i64>>, Option<bool>) {
    (
        (after.0 != before.0).then_some(after.0),
        (after.1 != before.1).then_some(after.1),
    )
}

/// One action done again.
pub(super) enum Redo {
    /// Conversations to the trash again, each with exactly the children that went with it then
    /// (none started since), said as the first time.
    Trash {
        went: Vec<(String, Vec<String>)>,
        line: SharedString,
    },
    /// Each of these, as Undo puts it back: removed again only while it is still so.
    Connector(Box<ConnectorConfig>),
    ServerModel {
        connector: String,
        kept: ServerModelSettings,
    },
    Wake {
        id: String,
        kept: Box<Wake>,
    },
    Schedule(String),
    Preset(Box<Preset>),
    Redirect(Box<alpaa_engine::redirect::ModelRedirect>),
    /// The pane of this conversation closed again.
    Pane(String),
    Unpin(String),
    Hide {
        connector: String,
        model: String,
        line: SharedString,
    },
    File {
        conversation: String,
        file: Attachment,
        line: SharedString,
    },
    Entry(&'static str),
    /// A conversation snoozed or settled again: only what the action changed, while it is still
    /// as Undo left it (`before`: when snoozed until, whether settled).
    Rest {
        id: String,
        before: (Option<i64>, bool),
        snoozed: Option<Option<i64>>,
        settled: Option<bool>,
    },
    /// A project unpinned or its icon taken away again: only what the action changed, so what
    /// the user changed since (its name, its account) stays.
    Project {
        key: PathBuf,
        unpin: bool,
        drop_icon: bool,
        line: SharedString,
    },
    /// These children tidied away again, and no other (one at rest since stays in the track).
    Tidied {
        parent: String,
        ids: Vec<String>,
    },
    Detached(String),
}

/// A group done again by one Redo, and the line its notice showed (the palette's entry).
pub(super) struct Group {
    pub(super) line: SharedString,
    redos: Vec<Redo>,
}

/// The groups Undo took back, the one taken back last at the end: Redo takes it first.
#[derive(Default)]
pub(super) struct Redos {
    groups: Vec<Group>,
}

impl Redos {
    /// Kept at most: the oldest goes first (the notice offers fewer undos than this).
    const KEPT: usize = 16;

    /// A group was taken back: `redos` does it again; None, it cannot be done again, and
    /// nothing taken back before it is offered any longer.
    pub(super) fn undone(&mut self, line: SharedString, redos: Option<Vec<Redo>>) {
        match redos {
            Some(redos) => {
                self.groups.push(Group { line, redos });
                if self.groups.len() > Self::KEPT {
                    self.groups.remove(0);
                }
            }
            None => self.groups.clear(),
        }
    }

    /// The group Redo does now, taken out.
    pub(super) fn take(&mut self) -> Option<Group> {
        self.groups.pop()
    }

    /// The group Redo would do now (the palette names it).
    pub(super) fn next(&self) -> Option<&Group> {
        self.groups.last()
    }

    /// A new action: what was taken back before it no longer comes back.
    pub(super) fn clear(&mut self) {
        self.groups.clear();
    }
}

impl Workspace {
    /// What does `undo` again, read before it is taken back (the state the action left);
    /// None for an action no gesture does again the same way. `line`: its notice's.
    pub(super) fn redo_of(
        &self,
        undo: &Undoable,
        line: &SharedString,
        cx: &gpui::App,
    ) -> Option<Redo> {
        // Copied, each: the undo is consumed as it is taken back, and Redo keeps the few ids
        // and names that do it again, and what Undo puts back to know it again (a share for the
        // lines).
        Some(match undo {
            // Allocated: each conversation with the children in the trash with it (a few).
            Undoable::Trash { ids, .. } => Redo::Trash {
                went: ids
                    .iter()
                    .map(|id| (id.clone(), self.model.read(cx).engine.trashed_with(id)))
                    .collect(),
                line: line.clone(),
            },
            Undoable::Connector { config, .. } => Redo::Connector(config.clone()),
            Undoable::ServerModel {
                connector,
                settings,
                ..
            } => Redo::ServerModel {
                connector: connector.clone(),
                kept: settings.clone(),
            },
            Undoable::Wake { id, wake, .. } => Redo::Wake {
                id: id.clone(),
                kept: wake.clone(),
            },
            Undoable::Schedule { schedule, .. } => Redo::Schedule(schedule.id.clone()),
            Undoable::Preset { preset, .. } => Redo::Preset(preset.clone()),
            Undoable::Redirect { rule, .. } => Redo::Redirect(rule.clone()),
            Undoable::Pane(closed) => Redo::Pane(closed.conv.clone()),
            Undoable::Unpin { id, .. } => Redo::Unpin(id.clone()),
            Undoable::Hide { connector, model } => Redo::Hide {
                connector: connector.clone(),
                model: model.clone(),
                line: line.clone(),
            },
            Undoable::File {
                conversation, file, ..
            } => Redo::File {
                conversation: conversation.clone(),
                file: file.clone(),
                line: line.clone(),
            },
            Undoable::Entry(entry) => Redo::Entry(entry),
            Undoable::Rest {
                id,
                snoozed,
                settled,
            } => {
                let meta = self.model.read(cx).meta(id)?;
                let before = (*snoozed, *settled);
                let (snoozed, settled) = rest_changes(before, (meta.snoozed, meta.settled));
                Redo::Rest {
                    id: id.clone(),
                    before,
                    snoozed,
                    settled,
                }
            }
            Undoable::Project { key, state: was } => {
                let now = self.model.read(cx).projects.state(key);
                Redo::Project {
                    key: key.clone(),
                    unpin: was.pinned.is_some() && now.pinned.is_none(),
                    drop_icon: was.icon.is_some() && now.icon.is_none(),
                    line: line.clone(),
                }
            }
            Undoable::Tidied { parent, ids } => Redo::Tidied {
                parent: parent.clone(),
                ids: ids.clone(),
            },
            Undoable::Detached { id, .. } => Redo::Detached(id.clone()),
            _ => return None,
        })
    }

    /// Cmd/Ctrl+Shift+Z, Ctrl+Y: Redo once per press (a key held down repeats it).
    pub(super) fn redo_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gestures.redo_key.press() {
            self.redo(window, cx);
        }
    }

    /// The group taken back last, done again. Its notice comes back with Undo, and the groups
    /// taken back before it stay offered.
    pub(super) fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.gestures.redos.take() else {
            return;
        };
        let holds = {
            let model = self.model.read(cx);
            // Copied: the settings as they are now (once per Redo).
            let config = model.engine.config();
            let seen = |id: &str| model.meta(id).map(Seen::of);
            group.redos.iter().all(|r| r.holds(&config, seen))
        };
        // Changed since the undo: acting would hit something else, so the chain ends.
        if !holds {
            self.gestures.redos.clear();
            cx.notify();
            return;
        }
        self.gestures.quiet = true;
        for redo in group.redos {
            self.redo_one(redo, window, cx);
        }
        self.gestures.quiet = false;
        cx.notify();
    }

    fn redo_one(&mut self, redo: Redo, window: &mut Window, cx: &mut Context<Self>) {
        // Shared: the engine's handle, for the calls below.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        match redo {
            Redo::Trash { went, line } => self.trash_again(went, &line, cx),
            Redo::Connector(kept) => self.remove_connector(&kept.id, cx),
            Redo::ServerModel { connector, kept } => {
                self.remove_server_model(&connector, &kept.id, cx)
            }
            Redo::Wake { id, kept } => self.stop_wake(&id, &kept.name, cx),
            Redo::Schedule(id) => self.remove_schedule(&id, cx),
            Redo::Preset(kept) => self.remove_preset(&kept.name, cx),
            Redo::Redirect(kept) => self.remove_redirect(&kept.from, cx),
            Redo::Pane(id) => {
                if let Some(k) = self.model.read(cx).panes.find(&id) {
                    self.close_pane(k, window, cx);
                }
            }
            // Pinned again by the undo: unpinned once more (a pin made meanwhile stays one).
            Redo::Unpin(id) => {
                if self.pinned_at(&id, cx).is_some() {
                    self.toggle_pin(id, cx);
                }
            }
            Redo::Hide {
                connector,
                model,
                line,
            } => {
                engine.hide_model(&connector, &model, true);
                self.notify(&line, Some(Undoable::Hide { connector, model }), cx);
            }
            Redo::File {
                conversation,
                file,
                line,
            } => {
                // Allocated: the draft's list as it will be.
                let mut files = self.model.read(cx).files(&conversation).to_vec();
                let Some(at) = files.iter().position(|f| *f == file) else {
                    return;
                };
                files.remove(at);
                self.model
                    .update(cx, |m, cx| m.set_files(&conversation, files, cx));
                let undo = Undoable::File {
                    conversation,
                    at,
                    file,
                };
                self.notify(&line, Some(undo), cx);
            }
            Redo::Entry(entry) => self.hide_entry(entry, cx),
            // By the gesture's own way, said and undone as the first time.
            Redo::Rest {
                id,
                snoozed,
                settled,
                ..
            } => {
                if snoozed.is_some() || settled.is_some() {
                    self.rest(id, snoozed, settled, cx);
                }
            }
            Redo::Project {
                key,
                unpin,
                drop_icon,
                line,
            } => {
                let was = self.model.read(cx).projects.state(&key);
                // Copied: the notice keeps the state before, the project the state after.
                let mut state = was.clone();
                if unpin {
                    state.pinned = None;
                }
                if drop_icon {
                    state.icon = None;
                }
                if state == was {
                    return;
                }
                // Copied: the notice keeps the project it gives back.
                let undo = Undoable::Project {
                    key: key.clone(),
                    state: was,
                };
                self.notify(&line, Some(undo), cx);
                self.set_project_state(key, state, cx);
            }
            // The tidy's own way, on its children alone: one come to rest since was not in the
            // group and stays in the track, as one at work again.
            Redo::Tidied { parent, ids } => {
                let ids = engine.retidy(&parent, &ids);
                if !ids.is_empty() {
                    let text = alpaa_engine::subchats::track::tidied(ids.len());
                    self.notify(&text, Some(Undoable::Tidied { parent, ids }), cx);
                }
            }
            Redo::Detached(id) => self.detach_child(id, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &'static str) -> SharedString {
        SharedString::new_static(text)
    }

    fn ids(group: Option<Group>) -> Vec<String> {
        group
            .map(|g| {
                g.redos
                    .into_iter()
                    .map(|r| match r {
                        Redo::Schedule(id) => id,
                        _ => String::new(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The group taken back last is done again first; a group that cannot be done again ends
    /// what was taken back before it; a new action ends them all.
    #[test]
    fn redo_goes_back_the_way_undo_came() {
        let mut r = Redos::default();
        r.undone(line("b"), Some(vec![Redo::Schedule("b".into())]));
        r.undone(line("a"), Some(vec![Redo::Schedule("a".into())]));
        assert_eq!(r.next().map(|g| g.line.as_ref()), Some("a"));
        assert_eq!(ids(r.take()), ["a"]);
        assert_eq!(ids(r.take()), ["b"]);
        assert!(r.take().is_none());

        r.undone(line("c"), Some(vec![Redo::Schedule("c".into())]));
        r.undone(line("git"), None);
        assert!(r.next().is_none(), "nothing past what cannot be done again");

        r.undone(line("d"), Some(vec![Redo::Schedule("d".into())]));
        r.clear();
        assert!(r.take().is_none(), "a new action ends the chain");
    }

    /// A snooze of a settled conversation changed only when it is snoozed until: done again, it
    /// leaves whether it is settled alone, and the other way round.
    #[test]
    fn a_rest_done_again_changes_only_what_the_gesture_changed() {
        assert_eq!(
            rest_changes((None, true), (Some(5), true)),
            (Some(Some(5)), None)
        );
        assert_eq!(
            rest_changes((Some(5), false), (Some(5), true)),
            (None, Some(true))
        );
    }

    /// A group keeps its actions in the order they were first done.
    #[test]
    fn a_group_is_done_again_in_its_order() {
        let mut r = Redos::default();
        let group = vec![Redo::Schedule("1".into()), Redo::Schedule("2".into())];
        r.undone(line("two"), Some(group));
        assert_eq!(ids(r.take()), ["1", "2"]);
    }
}
