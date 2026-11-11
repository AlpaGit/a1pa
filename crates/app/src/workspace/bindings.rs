//! The window's actions, as the keymap and the palette run them (AGENTS.md §7: no shortcut
//! hard-coded in a handler), and the keys that reach the window itself.

use alpaa_core::{Decision, Mode};
use alpaa_engine::conversations::Out;
use alpaa_engine::git::Op;
use gpui::{
    Context, Div, InteractiveElement, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, MouseButton,
    Stateful, prelude::FluentBuilder,
};

use super::{Page, Workspace};
use crate::actions::*;

impl Workspace {
    /// Files dropped on the window (or by a script, as the system drops them): they join the
    /// draft of the conversation shown.
    pub fn drop_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show(Page::Thread, window, cx);
        self.composer.update(cx, |c, cx| c.join_paths(paths, cx));
    }

    /// Words pasted into the composer by a script, as a paste brings them (`plain`: kept in
    /// line, as Cmd/Ctrl+Shift+V does), never through the system's clipboard.
    pub fn paste_words(
        &mut self,
        text: String,
        plain: bool,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show(Page::Thread, window, cx);
        self.composer
            .update(cx, |c, cx| c.paste_words_given(text, plain, window, cx));
    }

    pub(super) fn bind_actions(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            // Another key: an undo key held down before is let go.
            if ev.keystroke.key != "z" {
                this.undo_key.release();
            }
            // A shortcut typed: the hints are not what the user wants.
            this.hints_off(window, cx);
            this.key_pressed(ev, cx)
        }))
        .on_modifiers_changed(cx.listener(|this, ev: &ModifiersChangedEvent, window, cx| {
            this.modifiers_changed(ev, window, cx)
        }))
        .capture_key_up(cx.listener(|this, ev: &KeyUpEvent, _, _| {
            if ev.keystroke.key == "z" {
                this.undo_key.release();
            }
        }))
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            this.type_into_composer(ev, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &PasteInComposer, window, cx| this.paste_in_composer(window, cx)),
        )
        .on_action(cx.listener(|this, _: &AttachFiles, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.pick_files(window, cx));
        }))
        .on_action(cx.listener(|this, _: &AttachEditor, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.join_editor(cx));
        }))
        .on_action(cx.listener(|this, _: &Dictate, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.dictate(cx));
        }))
        .on_action(cx.listener(|this, _: &DictationSettings, window, cx| {
            this.show_setting(alpaa_engine::setting_list::Setting::Dictation, window, cx);
        }))
        .on_action(cx.listener(|this, _: &UnfoldPastes, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer
                .update(cx, |c, cx| c.unfold_pastes(window, cx));
        }))
        // The composer's menus from the keyboard: the "+" menu, the agent's mode, the folder.
        .on_action(cx.listener(|this, _: &OpenAddMenu, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.toggle_plus(window, cx));
        }))
        .on_action(cx.listener(|this, _: &OpenModeMenu, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer
                .update(cx, |c, cx| c.toggle_mode_menu(window, cx));
        }))
        .on_action(cx.listener(|this, _: &ShowTrack, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.toggle_track(window, cx));
        }))
        .on_action(cx.listener(|this, _: &TidyChildren, _, cx| this.tidy_children(cx)))
        .on_action(cx.listener(|this, _: &StopChildren, _, cx| this.stop_children(cx)))
        .on_action(cx.listener(|this, _: &DetachChat, _, cx| this.detach_shown(cx)))
        .on_action(cx.listener(|this, _: &OpenParent, _, cx| this.open_parent(cx)))
        .on_action(cx.listener(|this, _: &OpenFolderMenu, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer
                .update(cx, |c, cx| c.toggle_folder_menu(window, cx));
        }))
        .on_action(cx.listener(|this, _: &AttachContext, window, cx| {
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.open_context(window, cx));
        }))
        // Files dropped anywhere on the window join the draft of the conversation shown.
        .on_drop(
            cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                // Copied: the paths are the drop's, the join reads them on another thread.
                this.drop_files(paths.paths().to_vec(), window, cx)
            }),
        )
        // A file's lines page while they show, from the git panel too (its arrows change the file).
        .on_action(cx.listener(|this, _: &PageUp, _, cx| match this.page {
            Page::Diff => this.diff.update(cx, |d, cx| d.page(true, cx)),
            _ => this.thread.update(cx, |t, cx| t.page(true, cx)),
        }))
        .on_action(cx.listener(|this, _: &PageDown, _, cx| match this.page {
            Page::Diff => this.diff.update(cx, |d, cx| d.page(false, cx)),
            _ => this.thread.update(cx, |t, cx| t.page(false, cx)),
        }))
        .on_action(
            cx.listener(|this, _: &NewConversation, window, cx| this.new_conversation(window, cx)),
        )
        .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
            let shown = this.sidebar_shown(window);
            this.set_sidebar(!shown, window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &CommandPalette, window, cx| this.open_palette(window, cx)),
        )
        .on_action(cx.listener(|this, _: &ModelPicker, window, cx| {
            // One dialog at a time: the palette and the side question close under the picker.
            this.palette = None;
            this.side = None;
            this.show(Page::Thread, window, cx);
            this.composer.update(cx, |c, cx| c.open_picker(window, cx));
        }))
        .on_action(
            cx.listener(|this, _: &FocusComposer, window, cx| this.show(Page::Thread, window, cx)),
        )
        .on_action(cx.listener(|this, _: &NextConversation, window, cx| this.step(1, window, cx)))
        .on_action(
            cx.listener(|this, _: &PreviousConversation, window, cx| this.step(-1, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &OpenSettings, window, cx| this.show(Page::Settings, window, cx)),
        )
        .on_action(cx.listener(|this, _: &UseReset, _, cx| {
            if let Some(id) = crate::thread::resettable(this.model.read(cx)) {
                this.ask_reset(id, cx);
            }
        }))
        .on_action(
            cx.listener(|this, _: &OpenUsage, window, cx| this.show(Page::Usage, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &OpenAnalytics, window, cx| {
                this.show(Page::Analytics, window, cx)
            }),
        )
        .on_action(cx.listener(|this, _: &AnalyticsByBuild, window, cx| {
            this.analytics_ranked(alpaa_engine::timing::Rank::Build, window, cx)
        }))
        .on_action(cx.listener(|this, _: &AnalyticsByTokens, window, cx| {
            this.analytics_ranked(alpaa_engine::timing::Rank::Tokens, window, cx)
        }))
        .on_action(
            cx.listener(|this, _: &OpenMemory, window, cx| this.show(Page::Memory, window, cx)),
        )
        .on_action(cx.listener(|this, _: &OptimizeInstructions, window, cx| {
            this.show(Page::Thread, window, cx);
            this.model.update(cx, |m, cx| m.optimize(None, cx));
        }))
        .on_action(
            cx.listener(|this, _: &OpenTrash, window, cx| this.show(Page::Trash, window, cx)),
        )
        .on_action(cx.listener(|this, _: &EditKeys, _, cx| {
            // What the palette calls each action, beside its name in the file.
            let labels = crate::palette::action_labels(&this.model, cx);
            crate::user_keys::edit(labels, cx)
        }))
        .on_action(
            cx.listener(|this, _: &ConnectPhone, window, cx| this.show(Page::Phone, window, cx)),
        )
        .on_action(cx.listener(|this, _: &NextUnseen, window, cx| this.next_unseen(window, cx)))
        // The comments of the conversation shown, the field's words with them.
        .on_action(cx.listener(|this, _: &SendComments, _, cx| {
            this.diff.update(cx, |d, cx| d.take_editor(cx));
            this.model.update(cx, |m, cx| {
                // Copied: the model sends from it past this borrow.
                if let Some(id) = m.current.clone() {
                    m.send_comments(&id, &id, cx);
                }
            })
        }))
        .on_action(cx.listener(|this, _: &MarkUnread, _, cx| {
            this.model.update(cx, |m, cx| {
                // Copied: the model marks it past this borrow.
                if let Some(id) = m.current.clone() {
                    m.mark_unread(&id, cx);
                }
            })
        }))
        .on_action(cx.listener(|this, _: &HidePhoneEntry, _, cx| {
            this.hide_entry(alpaa_engine::config::ENTRY_PHONE, cx)
        }))
        .on_action(cx.listener(|this, _: &ShowEntries, _, cx| {
            this.model
                .read(cx)
                .engine
                .set_config(|c| c.hidden_entries.clear());
            this.follow_pairing(cx);
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &TrashConversation, _, cx| {
            if let Some(id) = this.model.read(cx).current.clone() {
                this.trash_conversation(id, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo_key(window, cx)))
        .on_action(
            cx.listener(|this, _: &StopReply, _, cx| this.model.update(cx, |m, cx| m.stop(cx))),
        )
        .on_action(cx.listener(|this, _: &UndoLast, window, cx| this.undo(window, cx)))
        .on_action(cx.listener(|this, _: &JumpToBottom, _, cx| {
            this.thread.update(cx, |t, cx| t.jump_to_bottom(cx))
        }))
        .on_action(cx.listener(|this, _: &RegenerateLastReply, window, cx| {
            // Owned: the model is read again below, and the branch takes the id.
            let Some(id) = this.model.read(cx).current.clone() else {
                return;
            };
            let asked = this
                .model
                .read(cx)
                .thread()
                .and_then(|t| crate::model::last_question(&t.items));
            if let Some((at, text)) = asked {
                this.branch(&id, at, (Out::text(text), Vec::new()), false, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ToggleGit, window, cx| this.toggle_git(window, cx)))
        .on_action(
            cx.listener(|this, _: &ToggleWorklist, window, cx| this.toggle_worklist(window, cx)),
        )
        .on_action(cx.listener(|this, _: &GitPull, _, cx| {
            this.model.update(cx, |m, cx| m.git_run(Op::Pull, cx))
        }))
        .on_action(cx.listener(|this, _: &GitPush, _, cx| {
            this.model.update(cx, |m, cx| m.git_run(Op::Push, cx))
        }))
        .on_action(
            cx.listener(|this, _: &RenameConversation, window, cx| this.start_rename(window, cx)),
        )
        .on_action(cx.listener(|this, _: &CopyLastReply, _, cx| this.copy_last_reply(cx)))
        .on_action(cx.listener(|this, _: &CopyMessage, _, cx| {
            this.thread.update(cx, |t, cx| t.copy_aimed(cx));
        }))
        .on_action(cx.listener(|this, _: &PreviousVersion, window, cx| {
            if let Some(id) = this.thread.update(cx, |t, cx| t.version_to(true, cx)) {
                this.select(&id, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NextVersion, window, cx| {
            if let Some(id) = this.thread.update(cx, |t, cx| t.version_to(false, cx)) {
                this.select(&id, window, cx);
            }
        }))
        .on_action(
            cx.listener(|this, _: &alpaa_ui::markdown::CopySelection, _, cx| {
                this.copy_selection(cx)
            }),
        )
        .on_action(
            cx.listener(|this, _: &alpaa_ui::markdown::QuoteSelection, window, cx| {
                this.quote_selection(window, cx)
            }),
        )
        .on_action(cx.listener(|this, _: &CleanupReport, _, cx| {
            let report = this.model.read(cx).engine.cleanup_report();
            let text = crate::strings::cleanup_line(&report);
            this.notify(&text, None, cx);
        }))
        .on_action(cx.listener(|this, _: &CopyDiagnostic, _, cx| {
            // Built off this thread (it reads the disk), copied when it comes: a task of its
            // own, detached, that ends with the copy (a window gone by then copies nothing).
            let built = this
                .model
                .read(cx)
                .engine
                .diagnostic(env!("CARGO_PKG_VERSION"));
            cx.spawn(async move |this, cx| {
                let text = built.await;
                let _ = this.update(cx, |this, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    this.notify(crate::strings::diagnostic_copied(), None, cx);
                });
            })
            .detach();
        }))
        .on_action(
            cx.listener(|this, _: &TakeBackDraft, window, cx| this.take_back_draft(window, cx)),
        )
        .on_action(cx.listener(|this, _: &PinConversation, window, cx| this.pin_key(window, cx)))
        .on_action(cx.listener(|this, _: &OpenSideChat, window, cx| this.open_side(window, cx)))
        .on_action(
            cx.listener(|this, _: &SetGoal, window, cx| this.goal_words("", true, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &ShowGoal, window, cx| this.goal_words("", false, window, cx)),
        )
        .on_action(cx.listener(|this, _: &PauseGoal, window, cx| {
            this.goal_words("pause", false, window, cx)
        }))
        .on_action(cx.listener(|this, _: &ResumeGoal, window, cx| {
            this.goal_words("resume", false, window, cx)
        }))
        .on_action(cx.listener(|this, _: &ClearGoal, window, cx| {
            this.goal_words("clear", false, window, cx)
        }))
        .on_action(cx.listener(|this, _: &RegenerateTitle, _, cx| {
            if let Some(id) = this.model.read(cx).current.clone() {
                this.regenerate_title(&id, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &WriteCommitMessage, window, cx| {
            // The panel opens if it was closed, on the conversation shown.
            this.show(Page::Thread, window, cx);
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.write_message(cx));
        }))
        .on_action(cx.listener(|this, _: &ResolveConflicts, window, cx| {
            // The panel opens if it was closed, beside the conversation or the lines shown.
            if !matches!(this.page, Page::Thread | Page::Diff) {
                this.show(Page::Thread, window, cx);
            }
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.resolve(cx));
        }))
        .on_action(cx.listener(|this, _: &CreatePullRequest, window, cx| {
            // As resolving: the panel opens beside the conversation if it was closed.
            if !matches!(this.page, Page::Thread | Page::Diff) {
                this.show(Page::Thread, window, cx);
            }
            if !this.git.read(cx).is_open() {
                this.set_git(true, cx);
            }
            this.git.update(cx, |g, cx| g.open_pr_offered(window, cx));
        }))
        .on_action(cx.listener(|this, _: &StopResolving, _, cx| {
            this.git.update(cx, |g, cx| g.stop_resolving(cx));
        }))
        .on_action(cx.listener(|this, _: &CycleEffort, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_effort(cx)) {
                this.notify(alpaa_engine::effort::effort_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NextRecentModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_model(false, cx)) {
                this.notify(crate::strings::recent_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &PreviousRecentModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_model(true, cx)) {
                this.notify(crate::strings::recent_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NextModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.step_model(false, cx)) {
                this.notify(crate::strings::connector_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &PreviousModel, _, cx| {
            if !this.composer.update(cx, |c, cx| c.step_model(true, cx)) {
                this.notify(crate::strings::connector_models_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ResetModelOptions, _, cx| {
            this.composer.update(cx, |c, cx| c.reset_options(cx));
        }))
        .on_action(cx.listener(|this, _: &CycleSpeed, _, cx| {
            if !this.composer.update(cx, |c, cx| c.cycle_speed(cx)) {
                this.notify(crate::strings::speed_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &EffortUp, _, cx| {
            let takes = this.composer.read(cx).takes_efforts(cx);
            if !this.composer.update(cx, |c, cx| c.step_effort(true, cx)) && !takes {
                this.notify(alpaa_engine::effort::effort_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &EffortDown, _, cx| {
            let takes = this.composer.read(cx).takes_efforts(cx);
            if !this.composer.update(cx, |c, cx| c.step_effort(false, cx)) && !takes {
                this.notify(alpaa_engine::effort::effort_none(), None, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &FocusDecisions, window, cx| {
            this.show(Page::Thread, window, cx);
            this.thread
                .update(cx, |t, cx| t.focus_decisions(window, cx));
        }))
        // From the palette: the conversation shown's questions all taken as recommended (on a
        // card, the card's own handler answers first).
        .on_action(cx.listener(|this, _: &AcceptAllDecisions, _, cx| {
            this.thread.update(cx, |t, cx| t.accept_all(cx));
        }))
        .on_action(cx.listener(|this, _: &AutoAnswersFlip, _, cx| {
            let model = this.model.read(cx);
            if let Some(id) = model.current.as_deref() {
                let on = model.meta(id).and_then(|m| m.auto_answers);
                let on = on.unwrap_or_else(|| model.engine.auto_answers_setting());
                model.engine.set_auto_answers(id, Some(!on));
            }
        }))
        .on_action(cx.listener(|this, _: &FindInThread, window, cx| {
            // From another page, Escape brings the focus to the conversation, not to that page.
            let back = (this.page == Page::Thread)
                .then(|| window.focused(cx))
                .flatten();
            this.show(Page::Thread, window, cx);
            this.thread
                .update(cx, |t, cx| t.open_find(back, window, cx));
        }))
        .on_action(cx.listener(|this, _: &CycleTheme, _, cx| crate::cycle_theme(&this.model, cx)))
        .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
        .on_action(cx.listener(|this, _: &Stop, window, cx| this.escape(window, cx)))
        // Quitting quits for real, whatever keeps a1pa working (`background`).
        .on_action(|_: &Quit, _, cx| crate::background::quit(cx))
        .on_action(cx.listener(|this, _: &NextZone, window, cx| this.next_zone(false, window, cx)))
        .on_action(
            cx.listener(|this, _: &PreviousZone, window, cx| this.next_zone(true, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &NavigateBack, window, cx| this.navigate(true, window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &NavigateForward, window, cx| this.navigate(false, window, cx)),
        )
        .on_action(cx.listener(|this, _: &OpenConversation1, w, cx| this.open_nth(1, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation2, w, cx| this.open_nth(2, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation3, w, cx| this.open_nth(3, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation4, w, cx| this.open_nth(4, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation5, w, cx| this.open_nth(5, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation6, w, cx| this.open_nth(6, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation7, w, cx| this.open_nth(7, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation8, w, cx| this.open_nth(8, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation9, w, cx| this.open_nth(9, w, cx)))
        // The panes side by side: the active one closes, the N-th one is where one types.
        // Only on the conversations with nothing over them: elsewhere they would act unseen.
        .on_action(cx.listener(|this, _: &ClosePane, window, cx| {
            if this.panes_keys_act() {
                let at = this.model.read(cx).panes.active();
                this.close_pane(at, window, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &FocusPane1, w, cx| this.pane_key(0, w, cx)))
        .on_action(cx.listener(|this, _: &FocusPane2, w, cx| this.pane_key(1, w, cx)))
        .on_action(cx.listener(|this, _: &FocusPane3, w, cx| this.pane_key(2, w, cx)))
        .on_action(cx.listener(|this, _: &FocusPane4, w, cx| this.pane_key(3, w, cx)))
        .on_action(
            cx.listener(|this, _: &EvenPanes, _, cx| {
                this.model.update(cx, |m, cx| m.even_split(cx))
            }),
        )
        .on_action(
            cx.listener(|this, _: &FlipPanes, _, cx| this.model.update(cx, |m, cx| m.flip_row(cx))),
        )
        .map(|root| self.bind_agent(root, cx))
        .on_mouse_down(MouseButton::Left, |_, _, _| {})
    }

    /// The coding agent's mode for the conversation shown, and its approvals' answers
    /// (docs/CONNECTORS.md §6).
    fn bind_agent(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(
            cx.listener(|this, _: &ModePlan, _, cx| this.agent_mode(Some(Mode::Plan), cx)),
        )
        .on_action(cx.listener(|this, _: &ModeSupervised, _, cx| {
            this.agent_mode(Some(Mode::Supervised), cx)
        }))
        .on_action(cx.listener(|this, _: &ModeEdits, _, cx| this.agent_mode(Some(Mode::Edits), cx)))
        .on_action(cx.listener(|this, _: &ModeAuto, _, cx| this.agent_mode(Some(Mode::Auto), cx)))
        .on_action(cx.listener(|this, _: &ModeFull, _, cx| this.agent_mode(Some(Mode::Full), cx)))
        .on_action(
            cx.listener(|this, _: &RunPlan, _, cx| this.model.update(cx, |m, cx| m.run_plan(cx))),
        )
        .on_action(cx.listener(|this, _: &ModeAsSettings, _, cx| this.agent_mode(None, cx)))
        .on_action(cx.listener(|this, _: &SmartCompactFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_smart(cx))
        }))
        .on_action(cx.listener(|this, _: &SmartCompactAsSettings, _, cx| {
            this.model.update(cx, |m, cx| m.set_compact(None, cx))
        }))
        .on_action(cx.listener(|this, _: &ReviewFlip, _, cx| {
            this.model.update(cx, |m, cx| m.flip_review(cx))
        }))
        .on_action(cx.listener(|this, _: &ReviewAsSettings, _, cx| {
            this.model.update(cx, |m, cx| m.set_review(None, cx))
        }))
        .on_action(
            cx.listener(|this, _: &AllowApproval, _, cx| this.answer_first(Decision::Allow, cx)),
        )
        .on_action(cx.listener(|this, _: &AllowApprovalTurn, _, cx| {
            this.answer_first(Decision::AllowTurn, cx)
        }))
        .on_action(
            cx.listener(|this, _: &DenyApproval, _, cx| this.answer_first(Decision::Deny, cx)),
        )
    }

    fn agent_mode(&mut self, mode: Option<Mode>, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.set_mode(mode, cx));
    }

    fn answer_first(&mut self, decision: Decision, cx: &mut Context<Self>) {
        self.model.update(cx, |m, _| {
            m.answer_first(decision);
        });
    }
}
