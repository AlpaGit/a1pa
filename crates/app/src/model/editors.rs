//! "Open in …" (`alpaa_engine::editors`): the editors installed, looked for off the window's
//! thread with the CLIs (once the first frame is on its way, and when the window comes back), and
//! a project's folder or a changed file opened in one, at its line when the editor takes it. The
//! editor chosen is kept by the project (`ProjectState::editor`) and offered first there.

use std::path::{Path, PathBuf};

use alpaa_engine::editors::Editor;
use alpaa_engine::projects::ProjectState;
use gpui::Context;

use super::Model;

/// Editors a menu offers at most.
const MENU: usize = 3;

impl Model {
    /// Looks for the editors installed again; the list redraws only when it changes. A look
    /// under way is replaced (kept in the model: an older answer never lands after a newer).
    pub fn look_for_editors(&mut self, cx: &mut Context<Model>) {
        // Shared: the look runs off the window's thread.
        let engine = std::sync::Arc::clone(&self.engine);
        let found = cx
            .background_executor()
            .spawn(async move { engine.editors_installed() });
        self.editors_look = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |m, cx| {
                if m.editors != found {
                    m.editors = found;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// The editor project `key` offers first: the one it chose, while installed; else the one
    /// chosen last elsewhere (`editors::default_choice`), while installed; None: no choice to go
    /// by.
    fn chosen_for(&self, key: Option<&Path>) -> Option<&'static Editor> {
        let installed = |id: &str| {
            self.editors
                .iter()
                .find(|(e, _)| e.id == id)
                .map(|(e, _)| *e)
        };
        key.and_then(|k| self.projects.states.get(k))
            .and_then(|s| s.editor.as_deref())
            .and_then(installed)
            .or_else(|| {
                alpaa_engine::editors::default_choice(
                    self.projects.states.values(),
                    self.last_editor,
                )
                .and_then(installed)
            })
    }

    /// The editors installed, the one project `key` offers first ahead (`chosen_for`); `menu`:
    /// three at most (a menu keeps its own items in sight; the palette lists them all).
    pub fn editors_for(&self, key: Option<&Path>, menu: bool) -> Vec<&'static Editor> {
        let chosen = self.chosen_for(key).map(|e| e.id);
        let cap = if menu { MENU } else { usize::MAX };
        // Allocated: the few editors offered, once per menu opened.
        alpaa_engine::editors::ordered(&self.editors, chosen)
            .take(cap)
            .collect()
    }

    /// The editor the diff page's "Open the file" opens in for project `key`: its choice, or the
    /// one chosen last elsewhere; None: the system's app.
    pub fn file_opens_in(&self, key: Option<&Path>) -> Option<&'static Editor> {
        self.chosen_for(key)
    }

    /// The project that keeps the editor chosen for the conversation shown: its first folder's,
    /// as the list names projects, even when the git panel shows another of its folders.
    pub fn project_key(&self) -> Option<PathBuf> {
        // Owned: the caller keeps it past the model's borrow.
        self.folders()
            .first()
            .map(|f| self.projects.of(f).to_path_buf())
    }

    /// A changed file (`target`, of the repository `changed_in`) opened at the first line it
    /// changes in the editor project `key` goes by (`file_opens_in`), else with the system's app:
    /// the diff page's "Open the file". Nothing is chosen for the project by it: its editor
    /// is one already chosen.
    pub fn open_file(
        &mut self,
        target: PathBuf,
        changed_in: Option<PathBuf>,
        key: Option<PathBuf>,
        cx: &mut Context<Model>,
    ) {
        match self.file_opens_in(key.as_deref()) {
            Some(editor) => self.open_in_editor(editor, target, changed_in, None, cx),
            // A scenario or a capture opens nothing of the machine's.
            None if self.engine.opens_nothing() => {}
            None => cx.open_with_system(&target),
        }
    }

    /// `target` (a folder, or a changed file of the repository `changed_in`, at the first line
    /// it changes) opened in `editor`; once it started, it becomes project `key`'s (written only
    /// when it changes, a few bytes in `projects.json`) and the one chosen last. One that does
    /// not start, or stopped at once with an error, is said by the notice, with its words.
    pub fn open_in_editor(
        &mut self,
        editor: &'static Editor,
        target: PathBuf,
        changed_in: Option<PathBuf>,
        key: Option<PathBuf>,
        cx: &mut Context<Model>,
    ) {
        let Some((_, start)) = self.editors.iter().find(|(e, _)| e.id == editor.id) else {
            // Gone since the menu was drawn (uninstalled meanwhile): said, not silent.
            let line = crate::strings::editor_did_not_start_plain().replace("{name}", editor.name);
            cx.emit(super::Change::Told(line));
            return;
        };
        // Cloned: the engine opens it off the window's thread with its own copy (a path).
        let opened = self
            .engine
            .open_in_editor(editor, start.clone(), target, changed_in);
        cx.spawn(async move |this, cx| {
            let said = opened.await;
            this.update(cx, |m, cx| match said {
                None => m.chose_editor(editor, key),
                Some(why) => {
                    // Allocated: the line, once per editor that did not start.
                    let line = match why.trim() {
                        "" => crate::strings::editor_did_not_start_plain()
                            .replace("{name}", editor.name),
                        why => crate::strings::editor_did_not_start()
                            .replace("{name}", editor.name)
                            .replace("{why}", why),
                    };
                    cx.emit(super::Change::Told(line));
                }
            })
            .ok();
        })
        .detach();
    }

    /// `editor` started: the one chosen last, and project `key`'s from now on (written only when
    /// it changes).
    fn chose_editor(&mut self, editor: &'static Editor, key: Option<PathBuf>) {
        self.last_editor = Some(editor.id);
        let Some(key) = key else { return };
        let state = self.projects.state(&key);
        if state.editor.as_deref() != Some(editor.id) {
            self.engine.set_project(
                &key,
                ProjectState {
                    // Owned: the state keeps the editor's name.
                    editor: Some(editor.id.to_string()),
                    ..state
                },
            );
        }
    }
}
