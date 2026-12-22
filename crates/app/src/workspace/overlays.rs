//! What opens above the conversation (the palette, the other pages) and Escape, which closes it,
//! or else stops what the conversation does (AGENTS.md §3).

use gpui::{AppContext, Context, Window};

use super::{Page, Workspace};
use crate::actions::{EditLastMessage, EditQueued, FocusDecisions, SendQueuedNow};
use crate::palette::{Palette, PaletteEvent};
use crate::side_chat::{SideChatEvent, SideChatView};

impl Workspace {
    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        if self.palette.take().is_some() {
            self.focus_page(window, cx);
            cx.notify();
            return;
        }
        // The user's keys file, edited while a1pa stayed in front: its keys show in the palette.
        crate::user_keys::look(cx);
        self.prepare_palette(window, cx);
        let offers = crate::palette::Offers {
            undo: self.notice.as_ref().is_some_and(|n| n.offers_undo()),
            // A share of the line Redo would say again.
            redo: self.gestures.redos.next().map(|g| g.line.clone()),
            reopen: self.reopens_pane(cx),
            full_screen: window.is_fullscreen(),
            finding: self.thread.read(cx).finding(),
            thread: self
                .model
                .read(cx)
                .thread()
                .is_some_and(|t| !t.items.is_empty()),
            branches: self.has_branches(cx),
        };
        // Where "previous version" and "next version" would lead now, from the thread's cursor:
        // each entry is listed only when it leads somewhere.
        let versions = self.thread.update(cx, |t, cx| {
            (
                t.version_to(true, cx).is_some(),
                t.version_to(false, cx).is_some(),
            )
        });
        // The composer holds a folded paste: unfolding it is listed.
        let folded = !self.composer.read(cx).field().read(cx).pieces().is_empty();
        let palette =
            cx.new(|cx| Palette::new(self.model.clone(), offers, versions, folded, window, cx));
        // What "Optimize the instructions" offers, looked at again for the next opening (the
        // files may have changed since the conversation was shown); the project's scripts too
        // (its folders may have).
        self.model.update(cx, |m, cx| {
            m.look_instructions(cx);
            m.look_for_scripts(false, cx);
        });
        self.hold_palette(palette, window, cx);
    }

    pub(super) fn has_branches(&self, cx: &gpui::App) -> bool {
        self.model.read(cx).current == self.listed_current && !self.branch_family.is_empty()
    }

    pub(super) fn open_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .palette
            .as_ref()
            .is_some_and(|p| p.read(cx).is_branch_picker())
        {
            self.palette = None;
            self.focus_page(window, cx);
            cx.notify();
            return;
        }
        if self.has_branches(cx) {
            self.close_create(window, cx);
            self.prepare_palette(window, cx);
            // Shared: the branch palette reads live states from the same model.
            let palette = cx.new(|cx| {
                Palette::for_branches(self.model.clone(), &self.branch_family, window, cx)
            });
            self.hold_palette(palette, window, cx);
        }
    }

    fn prepare_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One dialog at a time, with each existing draft kept by its owner.
        self.close_row_menu(window, cx);
        self.close_side(cx);
        self.close_fresh(cx);
        self.close_export();
        self.close_import();
        self.close_cli_agent();
    }

    fn hold_palette(
        &mut self,
        palette: gpui::Entity<Palette>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._palette_sub = Some(cx.subscribe_in(
            &palette,
            window,
            |this: &mut Workspace, _, ev: &PaletteEvent, window, cx| {
                this.palette = None;
                match ev {
                    PaletteEvent::Dismiss => {}
                    PaletteEvent::Open(id) => this.select(id, window, cx),
                    PaletteEvent::OpenBranch(id) => {
                        // A branch removed while the palette was open cannot be selected.
                        let model = this.model.read(cx);
                        if model.current.as_ref() != Some(id)
                            && model.meta(id).is_some_and(|m| m.trashed.is_none())
                        {
                            this.select(id, window, cx);
                        }
                    }
                    // Owned: the notice keeps the id past this event for Undo.
                    PaletteEvent::TrashBranch(id) => this.trash_branch(id.clone(), cx),
                    PaletteEvent::OpenBeside(id) => this.open_beside(id, None, window, cx),
                    PaletteEvent::Decide(id) => {
                        this.select(id, window, cx);
                        // Once the thread shows it (its sync runs with the effects).
                        window.defer(cx, |window, cx| {
                            window.dispatch_action(Box::new(FocusDecisions), cx)
                        });
                    }
                    PaletteEvent::Found { id, index, words } => {
                        // The thread of the pane that shows it already, else the active one,
                        // where it is about to show.
                        this.thread_for(id, cx)
                            .update(cx, |t, cx| t.flash(id.clone(), *index, words.clone(), cx));
                        this.select(id, window, cx);
                    }
                    PaletteEvent::Theme(mode) => crate::set_theme(*mode, &this.model, cx),
                    PaletteEvent::TextScale(p) => {
                        crate::settings::set_text_scale(*p, &this.model, cx)
                    }
                    PaletteEvent::Language(choice) => crate::set_language(*choice, &this.model, cx),
                    PaletteEvent::Signature(choice) => {
                        crate::settings::set_signature(choice.clone(), &this.model, cx)
                    }
                    PaletteEvent::Import => {
                        this.open_import(window, cx);
                        return;
                    }
                    PaletteEvent::Reveal(alpaa_engine::setting_list::Setting::Import) => {
                        this.show_import_settings(window, cx);
                        return;
                    }
                    PaletteEvent::Server(preset) => {
                        this.show_server(*preset, window, cx);
                        return;
                    }
                    PaletteEvent::Agent(preset) => {
                        this.show_agent(preset, window, cx);
                        return;
                    }
                    PaletteEvent::Registry => {
                        this.show_registry(window, cx);
                        return;
                    }
                    PaletteEvent::Diagnose(id) => {
                        this.show_diagnostic(id, window, cx);
                        return;
                    }
                    PaletteEvent::Pick(pick) => {
                        // Owned by the composer's pick, which hands it to the engine.
                        let pick = pick.clone();
                        this.composer.update(cx, |c, cx| c.pick_model(pick, cx));
                    }
                    PaletteEvent::Slash(cmd, words) => {
                        // Copied: the command runs once the palette's event is handled.
                        let (cmd, words) = (*cmd, words.clone());
                        // The focus back in the field first, as for every entry: what the
                        // command opens takes it from there.
                        this.composer.read(cx).focus(window, cx);
                        this.run_slash(cmd, words, window, cx);
                        return;
                    }
                    PaletteEvent::Optimize(pick) => {
                        // Copied: the engine keeps the pick for the work's conversation.
                        let pick = pick.clone();
                        // The conversation shown first: the line under its composer says how
                        // the work goes, then the work's conversation opens.
                        this.show(Page::Thread, window, cx);
                        this.model.update(cx, |m, cx| m.optimize(pick, cx));
                    }
                    PaletteEvent::OptimizeUndo => {
                        let id = this.model.read(cx).current.clone();
                        if let Some(id) = id {
                            this.model.update(cx, |m, cx| m.optimize_undo(id, true, cx));
                        }
                    }
                    PaletteEvent::AddRules(rules) => {
                        // Copied: the engine takes the rules to write.
                        let rules = rules.clone();
                        this.model.update(cx, |m, cx| m.add_tool_rules(rules, cx));
                    }
                    PaletteEvent::Speed(speed) => {
                        let speed = speed.clone();
                        this.composer.update(cx, |c, cx| c.set_speed(speed, cx));
                    }
                    PaletteEvent::RunPlanIn(mode) => {
                        let mode = *mode;
                        this.model.update(cx, |m, cx| m.run_plan(Some(mode), cx));
                    }
                    PaletteEvent::Rotation(gesture) => match gesture.clone() {
                        alpaa_engine::rotation::Gesture::Switch(change) => {
                            this.model.read(cx).engine.switch_change(change);
                        }
                        alpaa_engine::rotation::Gesture::Project { key, state } => {
                            this.tie_project(key, state, cx);
                        }
                    },
                    PaletteEvent::Redirect(change) => {
                        this.model.read(cx).engine.redirect_change(change.clone());
                    }
                    // Through the composer, as a pick is: the models added for the next message go.
                    PaletteEvent::Preset(name) => this
                        .composer
                        .update(cx, |c, cx| c.apply_preset(name, window, cx)),
                    PaletteEvent::Task(does) => this.task_gesture(does, window, cx),
                    PaletteEvent::Always(n, k) => {
                        let (n, k) = (*n, *k);
                        this.model.update(cx, |m, cx| {
                            // Copied: the id, past the model's borrow.
                            if let Some(id) = m.current.clone() {
                                m.always(&id, n, k, cx);
                            }
                        });
                    }
                    PaletteEvent::Worklist(id) => {
                        // Copied: the list's id goes to the panel past the palette's borrow.
                        let id = id.clone();
                        this.show_worklist(id, window, cx);
                    }
                    PaletteEvent::WorklistDo(does) => {
                        // Copied: the gesture goes past the palette's borrow.
                        let does = does.clone();
                        this.worklist_do(does, window, cx);
                    }
                    PaletteEvent::Room(does) => {
                        // Copied: the gesture goes to the model past the palette's borrow.
                        let does = does.clone();
                        this.model.update(cx, |m, cx| m.room(does, cx));
                    }
                    PaletteEvent::JobOutput(job) => {
                        // Copied: the id and the job, past the model's borrow.
                        if let Some(id) = this.model.read(cx).current.clone() {
                            let job = job.clone();
                            this.model.update(cx, |_, cx| {
                                cx.emit(crate::model::Change::ShowJobOutput { id, job });
                            });
                        }
                    }
                    PaletteEvent::StopJobs(job) => {
                        let model = this.model.read(cx);
                        if let Some(id) = model.current.as_deref() {
                            model.engine.stop_jobs(id, job.as_deref());
                        }
                    }
                    PaletteEvent::Script(does) => {
                        use crate::palette::ScriptDoes;
                        match does {
                            ScriptDoes::Start(name) => {
                                this.model.update(cx, |m, cx| m.start_script(name, cx))
                            }
                            ScriptDoes::Stop(name) => {
                                this.model.update(cx, |m, _| m.stop_script(name))
                            }
                            ScriptDoes::Output(name) => {
                                // The git panel opens on the script's output.
                                this.set_git(true, cx);
                                this.git.update(cx, |g, cx| g.show_script(name, cx));
                            }
                        }
                    }
                    PaletteEvent::Folder(path) => cx.open_with_system(path),
                    PaletteEvent::Editor(editor) => this.model.update(cx, |m, cx| {
                        // Owned: the folder opened and the project that keeps the choice.
                        let Some(first) = m.folders().into_iter().next() else {
                            return;
                        };
                        let key = m.projects.of(&first).to_path_buf();
                        m.open_in_editor(editor, first, None, Some(key), cx);
                    }),
                    PaletteEvent::StopWake(name) => {
                        // Copied: the id, past the model's borrow.
                        if let Some(id) = this.model.read(cx).current.clone() {
                            this.stop_wake(&id, name, cx);
                        }
                    }
                    PaletteEvent::PauseWake(name, paused) => {
                        let model = this.model.read(cx);
                        if let Some(id) = model.current.as_deref() {
                            model.engine.pause_wake(id, name, *paused);
                        }
                    }
                    // Said in a line that tells, with its name: the settings rename it.
                    PaletteEvent::SavePreset => {
                        let model = this.model.read(cx);
                        let saved = model.engine.save_preset(model.current.as_deref());
                        if let Some(name) = saved {
                            let said =
                                alpaa_engine::presets::preset_saved().replace("{name}", &name);
                            this.notify(&said, None, cx);
                        }
                    }
                    PaletteEvent::Profile(profile) => {
                        let model = this.model.read(cx);
                        if let Some(id) = model.current.as_deref() {
                            // Owned: the engine keeps the profile's id with the conversation.
                            model.engine.set_profile(id, Some(profile.clone()));
                        }
                    }
                    PaletteEvent::Change(change) => {
                        this.model.read(cx).engine.apply_setting(*change);
                        // The list (its folded section) and the composer (its mode) follow.
                        this.model
                            .update(cx, |_, cx| cx.emit(crate::model::Change::List));
                    }
                    PaletteEvent::ImageOrder(order) => {
                        // Owned: the settings keep the order.
                        this.model.read(cx).engine.set_image_order(order.clone());
                    }
                    PaletteEvent::Reveal(setting) => {
                        this.show_setting(*setting, window, cx);
                        return;
                    }
                    PaletteEvent::Ready(agent) => {
                        let setting = alpaa_engine::setting_list::Setting::ReadyAgents;
                        this.show_setting(setting, window, cx);
                        let agent = *agent;
                        this.settings
                            .update(cx, |s, cx| s.show_ready(agent, window, cx));
                        return;
                    }
                    // Runs the action as its shortcut would, once the palette is gone.
                    PaletteEvent::Run(action) => {
                        // What the composer does comes back to the conversation first: from
                        // another page, nothing would take it.
                        let composing = [
                            &EditLastMessage as &dyn gpui::Action,
                            &EditQueued,
                            &SendQueuedNow,
                        ]
                        .iter()
                        .any(|a| a.partial_eq(action.as_ref()));
                        if composing && this.page != Page::Thread {
                            this.show(Page::Thread, window, cx);
                        }
                        this.focus_page(window, cx);
                        window.dispatch_action(action.boxed_clone(), cx);
                        return;
                    }
                }
                this.focus_page(window, cx);
                cx.notify();
            },
        ));
        palette.read(cx).focus(window, cx);
        self.palette = Some(palette);
        cx.notify();
    }

    /// Opens the side question of the conversation shown (or closes it, open).
    pub(super) fn open_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        if self.close_side(cx) {
            self.composer.read(cx).focus(window, cx);
            cx.notify();
            return;
        }
        let Some(id) = self.model.read(cx).current.clone() else {
            return;
        };
        self.palette = None;
        self.close_import();
        self.close_export();
        self.close_fresh(cx);
        self.close_cli_agent();
        // A share of the model for the dialog's own reads.
        let model = self.model.clone();
        let side = cx.new(|cx| SideChatView::new(model, id, window, cx));
        // The question being written when it closed, back in its field.
        if let Some(text) = self.side_typed.remove(side.read(cx).id()) {
            side.update(cx, |s, cx| s.retype(text, cx));
        }
        let sub = cx.subscribe_in(
            &side,
            window,
            |this: &mut Workspace, side, ev: &SideChatEvent, window, cx| match ev {
                SideChatEvent::Dismiss => {
                    this.close_side(cx);
                    this.composer.read(cx).focus(window, cx);
                    cx.notify();
                }
                SideChatEvent::Cleared => {
                    // Owned: the notice keeps the conversation it can put the side chat back in.
                    let id = side.read(cx).id().to_string();
                    this.notify(
                        alpaa_engine::side::said::side_cleared(),
                        Some(super::notice::Undoable::Side(id)),
                        cx,
                    );
                }
                SideChatEvent::Settings => this.show(Page::Settings, window, cx),
                SideChatEvent::Search(words) => this.use_selection(
                    crate::hooks::SelectionUse::Search,
                    // Owned by the palette's search, which outlives the event.
                    words.clone(),
                    window,
                    cx,
                ),
                SideChatEvent::OpenLink(url, way) => {
                    let integrated = this
                        .model
                        .read(cx)
                        .engine
                        .config()
                        .browser
                        .integrated_links();
                    if way.shared_browser(integrated) {
                        this.close_side(cx);
                        if !this.browser.read(cx).open {
                            this.toggle_browser(window, cx);
                        }
                        // Owned by the browser's navigation, which outlives this event.
                        let url = url.clone();
                        this.browser.update(cx, |browser, cx| {
                            browser.open_address(url, cx);
                            browser.focus_address(window, cx);
                        });
                    } else {
                        cx.open_url(url);
                    }
                }
            },
        );
        side.read(cx).focus(window, cx);
        self.side = Some((side, sub));
        cx.notify();
    }

    /// The side question's dialog closes; what is typed in its field and not asked stays with the
    /// window, for its conversation, until it opens again.
    pub(super) fn close_side(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((side, _)) = self.side.take() else {
            return false;
        };
        let side = side.read(cx);
        if side.typed(cx).trim().is_empty() {
            self.side_typed.remove(side.id());
        } else {
            // Owned: kept past the dialog (an id and the words typed).
            self.side_typed
                .insert(side.id().to_string(), side.typed(cx).to_string());
        }
        true
    }

    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_create(window, cx) {
            return;
        }
        // A first Escape stops a brief being written (what it wrote stays), a second closes. A
        // share of the dialog, past the workspace's borrow.
        if let Some(fresh) = self.fresh.as_ref().map(|(f, _)| f.clone())
            && fresh.update(cx, |f, cx| f.escape(cx))
        {
            cx.notify();
            return;
        }
        if self.close_import() {
            self.focus_page(window, cx);
        } else if self.close_side(cx)
            || self.close_fresh(cx)
            || self.close_export()
            || self.close_cli_agent()
        {
            self.composer.read(cx).focus(window, cx);
        } else if self.palette.take().is_some() {
            self.focus_page(window, cx);
        } else if self.page == Page::Diff && self.diff.update(cx, |d, cx| d.drop_pick(cx)) {
            // The lines picked let go first: Escape again closes the page.
        } else if self.page == Page::Settings && self.settings.update(cx, |s, cx| s.escape(cx)) {
            // An inline form in Settings closes first: Escape again leaves the page.
        } else if self.page != Page::Thread {
            self.show(Page::Thread, window, cx);
        }
        cx.notify();
    }

    /// Escape where no field, overlay or menu took it (a click in the thread, a button with the
    /// focus): what is open closes, else the composer does what Escape does there (closes the
    /// picker, leaves an edit, else stops the generation).
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A row's card that shows goes with it; Escape still does what it does (it appeared on
        // its own, it takes nothing from the key).
        if self.card_drawn(window) {
            self.close_card(cx);
        }
        if alpaa_ui::markdown::held_selection(cx).is_some() {
            alpaa_ui::markdown::clear_selection(cx);
        } else if self.create_choice.is_some()
            || self.side.is_some()
            || self.fresh.is_some()
            || self.export.is_some()
            || self.cli_agent.is_some()
            || self.palette.is_some()
            || self.import_pick.is_some()
            || self.page != Page::Thread
        {
            self.dismiss(window, cx);
        } else if self.thread.read(cx).finding() {
            self.thread.update(cx, |t, cx| t.close_find(window, cx));
        } else if self.git.read(cx).resolving(cx)
            || (self.git.read(cx).is_open() && self.git.read(cx).any_resolving(cx))
        {
            self.git.update(cx, |g, cx| g.stop_resolving(cx));
        } else if self.git.read(cx).writing_message(cx) {
            self.git.update(cx, |g, cx| g.stop_message(cx));
        } else {
            self.composer.update(cx, |c, cx| c.cancel(cx));
        }
    }
}
