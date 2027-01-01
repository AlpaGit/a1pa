//! The pages of the window and the panels beside them: which one shows, the git panel opened
//! or closed, the list shown or folded, the settings opened on one of their sections; and the
//! last import undone.

use gpui::{Context, Window};

use super::notice::Undoable;
use super::{Page, Workspace};
use crate::spend::Which;
use crate::strings as s;

/// How often the machine's memory in use is read while the window is active.
const LOAD_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

impl Workspace {
    /// Opens or closes the git panel, and remembers it.
    pub(super) fn set_git(&mut self, open: bool, cx: &mut Context<Self>) {
        // One panel at a time in that place: the work lists' gives way.
        if open {
            self.progress.update(cx, |p, cx| p.set_open(false, cx));
            self.worklist.update(cx, |w, cx| w.set_open(false, cx));
            self.requests.update(cx, |r, cx| r.set_open(false, cx));
            self.browser.update(cx, |b, cx| b.set_open(false, cx));
            self.bench.update(cx, |b, cx| b.set_open(false, cx));
        }
        self.git.update(cx, |g, cx| g.set_open(open, cx));
        self.model
            .read(cx)
            .engine
            .set_config(|c| c.git_panel = open);
        cx.notify();
    }

    /// Opens or closes the work lists' panel, in the git panel's place (it closes).
    pub(super) fn set_worklist(&mut self, open: bool, cx: &mut Context<Self>) {
        if open {
            self.progress.update(cx, |p, cx| p.set_open(false, cx));
            self.requests.update(cx, |r, cx| r.set_open(false, cx));
            self.browser.update(cx, |b, cx| b.set_open(false, cx));
            self.bench.update(cx, |b, cx| b.set_open(false, cx));
        }
        if open && self.git.read(cx).is_open() {
            self.set_git(false, cx);
        }
        self.worklist.update(cx, |w, cx| w.set_open(open, cx));
        cx.notify();
    }

    /// Opens or closes the external project requests panel, in the same right-hand slot.
    pub(super) fn set_requests(&mut self, open: bool, cx: &mut Context<Self>) {
        if open {
            self.progress.update(cx, |p, cx| p.set_open(false, cx));
            self.worklist.update(cx, |w, cx| w.set_open(false, cx));
            self.browser.update(cx, |b, cx| b.set_open(false, cx));
            self.bench.update(cx, |b, cx| b.set_open(false, cx));
        }
        if open && self.git.read(cx).is_open() {
            self.set_git(false, cx);
        }
        self.requests.update(cx, |r, cx| r.set_open(open, cx));
        cx.notify();
    }

    pub(super) fn toggle_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.requests.read(cx).is_open();
        self.set_requests(open, cx);
        if open {
            self.requests.read(cx).focus(window);
        } else {
            self.composer.read(cx).focus(window, cx);
        }
    }

    /// Opens the requests panel focused on `project`.
    pub(super) fn show_requests(
        &mut self,
        project: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_requests(true, cx);
        self.requests
            .update(cx, |r, cx| r.show_project(project, cx));
        self.requests.read(cx).focus(window);
    }

    /// Picks the target conversation for a request on `project`: its live orchestrator if one is
    /// linked, else creates a new conversation in `project` (applying `pick` when chosen).
    fn target_for_request(
        &mut self,
        project: &std::path::Path,
        pick: Option<alpaa_core::Pick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (String, bool) {
        let orch = {
            let m = self.model.read(cx);
            m.projects
                .state(project)
                .orchestrator
                .filter(|id| m.meta(id).is_some_and(|meta| meta.trashed.is_none()))
        };
        if let Some(id) = orch {
            self.select(&id, window, cx);
            self.show(Page::Thread, window, cx);
            return (id, true);
        }
        let id = self.model.update(cx, |m, cx| {
            m.new_conversation_in(vec![project.to_path_buf()], cx)
        });
        if let Some(pick) = pick {
            self.model.read(cx).engine.set_pick(&id, pick);
        }
        self.show(Page::Thread, window, cx);
        (id, false)
    }

    /// Opens the orchestrator (or a new chat in `project`) and prefills the composer so Alpa can
    /// paste images, adjust context, and send when ready.
    pub(super) fn prepare_request(
        &mut self,
        project: std::path::PathBuf,
        id: i64,
        pick: Option<alpaa_core::Pick>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (conv_id, _used_orch) = self.target_for_request(&project, pick, window, cx);
        self.model.update(cx, |m, _| {
            m.prepared_requests.insert(conv_id, (project, id));
        });
        self.composer.update(cx, |c, cx| c.prefill_draft(text, cx));
        self.composer.read(cx).focus(window, cx);
        self.notify(
            &s::requests_prepared_notice().replace("{id}", &id.to_string()),
            None,
            cx,
        );
    }

    /// Sends a request directly to the orchestrator (or a new chat in `project`) and marks it
    /// started on the tracker.
    pub(super) fn send_request_now(
        &mut self,
        project: std::path::PathBuf,
        id: i64,
        pick: Option<alpaa_core::Pick>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (conv_id, used_orch) = self.target_for_request(&project, pick.clone(), window, cx);
        // Only change the conversation's model when launching a fresh chat, never silently
        // override the orchestrator's own model (the model hint is already in the prompt text).
        let apply_pick = (!used_orch).then_some(pick).flatten();
        self.model
            .read(cx)
            .engine
            .send_request(project, id, conv_id, apply_pick, text);
        self.notify(
            &s::requests_sent_notice().replace("{id}", &id.to_string()),
            None,
            cx,
        );
    }

    /// Sets or clears conversation `conv_id` as the orchestrator of its project.
    pub(super) fn toggle_orchestrator(&mut self, conv_id: String, cx: &mut Context<Self>) {
        let Some((project, project_name, was_orch)) = ({
            let m = self.model.read(cx);
            let folder = m.meta(&conv_id).and_then(|meta| meta.folders.first());
            folder.map(|f| {
                let key = m.projects.of(f).to_path_buf();
                let name = m.projects.name(&key);
                let is_orch =
                    m.projects.state(&key).orchestrator.as_deref() == Some(conv_id.as_str());
                (key, name, is_orch)
            })
        }) else {
            return;
        };
        let was = self.model.read(cx).projects.state(&project);
        let next = alpaa_engine::projects::ProjectState {
            orchestrator: (!was_orch).then_some(conv_id),
            ..was
        };
        let line = if was_orch {
            s::requests_orchestrator_cleared().replace("{project}", &project_name)
        } else {
            s::requests_orchestrator_set().replace("{project}", &project_name)
        };
        self.set_project_state(project, next, cx);
        self.notify(&line, None, cx);
    }

    pub(super) fn toggle_worklist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.worklist.read(cx).is_open();
        self.set_worklist(open, cx);
        if open {
            self.progress.update(cx, |p, cx| p.set_open(false, cx));
            // Opened from the keyboard: its items take the keys.
            self.worklist.update(cx, |w, cx| w.focus_items(window, cx));
        } else {
            // Closed: the focus goes back to the composer, never to what is no longer drawn.
            self.composer.read(cx).focus(window, cx);
        }
    }

    pub(super) fn toggle_progress(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.progress.read(cx).open;
        if open {
            self.set_git(false, cx);
            self.set_worklist(false, cx);
            self.set_requests(false, cx);
            self.browser.update(cx, |b, cx| b.set_open(false, cx));
            self.bench.update(cx, |b, cx| b.set_open(false, cx));
        }
        self.progress.update(cx, |p, cx| {
            p.set_open(open, cx);
            if open {
                p.focus(window);
            }
        });
        if !open {
            self.composer.read(cx).focus(window, cx);
        }
        self.follow_tabs(cx);
        cx.notify();
    }

    pub(super) fn toggle_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.browser.read(cx).open;
        if open {
            self.progress.update(cx, |p, cx| p.set_open(false, cx));
            self.set_git(false, cx);
            self.set_worklist(false, cx);
            self.set_requests(false, cx);
            self.bench.update(cx, |b, cx| b.set_open(false, cx));
        }
        self.browser.update(cx, |b, cx| {
            b.set_open(open, cx);
            if open {
                b.focus_address(window, cx);
            }
        });
        self.follow_tabs(cx);
        if !open {
            self.composer.read(cx).focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_bench(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.bench.read(cx).open;
        if open {
            self.progress.update(cx, |p, cx| p.set_open(false, cx));
            self.set_git(false, cx);
            self.set_worklist(false, cx);
            self.set_requests(false, cx);
            self.browser.update(cx, |b, cx| b.set_open(false, cx));
        }
        self.bench.update(cx, |b, cx| {
            b.set_open(open, cx);
            if open {
                self.progress.update(cx, |p, cx| p.set_open(false, cx));
                b.focus(window, cx);
            }
        });
        if !open {
            self.composer.read(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// Work list `id` shown in the panel, opened (the palette's entry of a list); None: a new list
    /// of the project shown, its title field focused.
    pub(super) fn show_worklist(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_worklist(true, cx);
        self.worklist.update(cx, |w, cx| match id {
            Some(id) => {
                w.show_list(id, cx);
                w.focus_items(window, cx);
            }
            None => w.new_list(window, cx),
        });
    }

    /// A gesture of the palette's on a work list: run or pause it (from the conversation shown,
    /// as its panel's button does), export it or import one through the panel's file dialog.
    pub(super) fn worklist_do(
        &mut self,
        does: crate::palette::WorklistDo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::palette::WorklistDo;
        match does {
            WorklistDo::Run(list, on) => {
                let model = self.model.read(cx);
                // Copied: the conversation it runs from, past the model's borrow; the engine's
                // handle shared with the task.
                let (from, engine) = (model.current.clone(), std::sync::Arc::clone(&model.engine));
                // Off the window's thread, as the panel's button: a coordinator may be made, the
                // list's file written.
                gpui::AppContext::background_spawn(cx, async move {
                    engine.worklist_run(&list, on, from)
                })
                .detach();
            }
            WorklistDo::Export(list) => {
                self.show_worklist(Some(list), window, cx);
                self.worklist.update(cx, |w, cx| w.export(cx));
            }
            WorklistDo::Import => {
                self.set_worklist(true, cx);
                self.worklist.update(cx, |w, cx| w.import(cx));
            }
        }
    }

    pub(super) fn toggle_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.git.read(cx).is_open() {
            self.close_git(window, cx);
        } else {
            self.set_git(true, cx);
        }
    }

    /// Closes the git panel; a file's lines opened from it go with it, back to the conversation.
    pub(super) fn close_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_git(false, cx);
        if self.page == Page::Diff {
            self.show(Page::Thread, window, cx);
        }
    }

    pub(super) fn sidebar_shown(&self, _window: &Window) -> bool {
        self.list_open()
    }

    pub(super) fn set_sidebar(&mut self, show: bool, _window: &Window, cx: &mut Context<Self>) {
        if self.narrow {
            self.sidebar_narrow = show;
        } else {
            self.sidebar = show;
        }
        // The foot's phone row shows with the list: its code too.
        self.follow_pairing(cx);
        cx.notify();
    }

    pub fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        // Another page: the side question above the conversation closes (kept in the engine),
        // and so does the import's dialog.
        self.close_side(cx);
        self.close_fresh(cx);
        self.close_import();
        self.close_export();
        self.page = if self.page == page && page != Page::Thread {
            Page::Thread
        } else {
            page
        };
        self.notice_place.page_shown(
            self.page,
            self.notice.is_some() || !self.update_toast_hidden(),
        );
        self.notice_seen(self.window_active, cx);
        if self.page == Page::Phone {
            self.phone.update(cx, |p, cx| p.opened(cx));
        }
        if self.page == Page::Trash {
            self.trash.update(cx, |t, _| t.opened());
        }
        self.follow_pairing(cx);
        self.follow_looking(cx);
        if self.page == Page::Thread {
            self.composer.read(cx).focus(window, cx);
        } else if self.page == Page::Settings
            && !crate::settings::wide(window)
            && self.settings.read(cx).index_drawn(window)
        {
            // Narrow, the list of the sections is the page: its arrows work at once.
            window.focus(&self.settings.read(cx).index_focus());
        } else {
            window.focus(&self.page_focus);
        }
        // What this computer holds to import may have changed since the settings were last open.
        if self.page == Page::Settings {
            self.model.read(cx).engine.import_scan();
        }
        // The provider rows look at the machine while the settings show them.
        let shown = self.page == Page::Settings;
        self.settings.update(cx, |s, cx| s.shown(shown, cx));
        let spent = match self.page {
            Page::Analytics => Some(Which::Analytics),
            Page::Usage => Some(Which::Usage),
            _ => None,
        };
        self.spend.update(cx, |s, cx| s.shown(spent, cx));
        self.follow_machine(cx);
        cx.notify();
    }

    /// The agents' processes are read only while their page shows, whatever way the page
    /// changed (a conversation clicked in the list, a rename, a pane): called by `show` and at
    /// each change the window is told of (its observer of itself).
    pub(super) fn follow_machine(&mut self, cx: &mut Context<Self>) {
        let shown = self.page == Page::Machine;
        self.machine.update(cx, |m, cx| m.shown(shown, cx));
    }

    /// The machine's meter runs only while it is drawn: the list shows (not the settings' index
    /// in its place) and the user did not hide it. Called at each change the window is told of.
    pub(super) fn follow_meter(&mut self, cx: &mut Context<Self>) {
        let shown = crate::meter::Shown {
            drawn: self.list_open() && self.page != Page::Settings && self.meter_kept(cx),
            // A capture stands for the user's window.
            front: self.window_active || crate::screen::capture(),
            open: self.page == Page::Machine,
        };
        self.meter.update(cx, |m, cx| m.follow(shown, cx));
    }

    /// Whether the user keeps the machine's meter at the foot of the list.
    pub(super) fn meter_kept(&self, cx: &gpui::App) -> bool {
        let engine = &self.model.read(cx).engine;
        !engine.entry_hidden(alpaa_engine::config::ENTRY_MACHINE)
    }

    /// The machine's memory in use read every few seconds while the window is active (a capture's
    /// too), off the window's thread, for the line under the composer; nothing read otherwise.
    pub(super) fn follow_load(&mut self, active: bool, cx: &mut Context<Self>) {
        if !(active || crate::screen::capture()) {
            self._load = None;
            return;
        }
        if self._load.is_some() {
            return;
        }
        let model = self.model.downgrade();
        self._load = Some(cx.spawn(async move |_, cx| {
            loop {
                let load = cx
                    .background_executor()
                    .spawn(async { alpaa_engine::machine::load() })
                    .await;
                if model.update(cx, |m, cx| m.set_load(load, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(LOAD_EVERY).await;
            }
        }));
    }

    /// Stops the processes the agents of the conversation shown started (the palette's entry):
    /// its turn first, as a Stop.
    pub(super) fn end_processes(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if let Some(id) = model.current.as_deref() {
            model.engine.end_processes(id);
        }
    }

    /// The settings, on a setting's section (the palette's "Settings: ...").
    pub(super) fn show_setting(
        &mut self,
        setting: alpaa_engine::setting_list::Setting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Settings {
            self.show(Page::Settings, window, cx);
        }
        self.settings
            .update(cx, |s, cx| s.reveal(setting, window, cx));
    }

    /// The settings, a server being added from `preset` (the palette's "Add a server").
    pub(super) fn show_server(
        &mut self,
        preset: Option<&'static alpaa_engine::servers::Preset>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Settings {
            self.show(Page::Settings, window, cx);
        }
        self.settings.update(cx, |s, cx| {
            s.reveal(alpaa_engine::setting_list::Setting::Connectors, window, cx);
            s.open_server(preset, window, cx);
        });
    }

    /// The settings, at the connectors, an agent added from `preset` and being read there.
    pub(super) fn show_agent(
        &mut self,
        preset: &'static alpaa_engine::agents::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Settings {
            self.show(Page::Settings, window, cx);
        }
        self.settings.update(cx, |s, cx| {
            s.reveal(alpaa_engine::setting_list::Setting::Connectors, window, cx);
            s.add_agent(Some(preset), cx);
        });
    }

    /// The settings, at the "Other agent" row opened, the ACP registry read in it (the
    /// palette's "Agents of the ACP registry").
    pub(super) fn show_registry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Settings {
            self.show(Page::Settings, window, cx);
        }
        // The row opened is brought into view by its opening.
        self.settings.update(cx, |s, cx| {
            s.open_row(
                &alpaa_engine::providers::ProviderId::OwnAgent(None),
                window,
                cx,
            );
            s.read_registry(cx);
        });
    }

    /// The settings, at the connectors, a provider's row opened (the welcome's rows).
    pub(super) fn show_provider(
        &mut self,
        id: &alpaa_engine::providers::ProviderId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Settings {
            self.show(Page::Settings, window, cx);
        }
        self.settings.update(cx, |s, cx| {
            s.reveal(alpaa_engine::setting_list::Setting::Connectors, window, cx);
            s.open_row(id, window, cx);
        });
    }

    /// The settings, at connector `id`'s provider row opened, what a1pa sees of its program
    /// shown and read again (the palette's "Program diagnostic").
    pub(super) fn show_diagnostic(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let provider = self
            .model
            .read(cx)
            .connectors
            .iter()
            .find(|v| v.config.id == id)
            .map(|v| alpaa_engine::providers::provider_of(&v.config));
        let Some(provider) = provider else {
            return;
        };
        self.show_provider(&provider, window, cx);
        self.settings.update(cx, |s, cx| s.diagnose(id, cx));
    }

    /// The settings, at the import of everything (the palette's "Settings: Import
    /// conversations").
    pub(super) fn show_import_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Settings {
            self.show(Page::Settings, window, cx);
        }
        self.settings.update(cx, |s, cx| s.reveal_import(cx));
    }

    /// Undoes the last import: what it made goes to the trash at once, and the notice can bring
    /// it back (AGENTS.md §3: undo rather than confirm).
    pub(super) fn undo_import(&mut self, cx: &mut Context<Self>) {
        let engine = self.model.read(cx).engine.clone();
        let ids = engine.import_undo();
        if ids.is_empty() {
            return;
        }
        let model = self.model.read(cx);
        // Copied: the branch the next row opens (`family_member`), used past the model's borrow.
        let next = model
            .families()
            .into_iter()
            .find(|f| f.members.iter().all(|m| !ids.contains(m)))
            .map(|f| model.family_member(&f).clone());
        // The panes that showed them close; the last one shows the next conversation.
        let panes = self
            .model
            .update(cx, |m, cx| m.went(&ids, next.as_deref(), cx));
        let text = match ids.len() {
            1 => s::import_trashed_one().to_string(),
            n => s::import_trashed_many().replace("{n}", &n.to_string()),
        };
        let undo = Undoable::Trash {
            ids,
            shown: None,
            panes,
        };
        self.notify(&text, Some(undo), cx);
    }
}
