//! Every action of the window a key can reach, in a fixed order, grouped by what it acts on, each
//! called by what it does whatever the moment (docs/INTERFACE.md §4, Clavier): the Shortcuts
//! section of the settings lists them with their keys, and the keys file names each one beside
//! its line. Not the palette's entries of the moment, whose words say a state ("Unpin") and which
//! leave out what does not apply now.

use gpui::{Action, SharedString};

use super::*;
use crate::strings as s;
use alpaa_ui::markdown::{CopySelection, QuoteSelection};

/// The actions of one topic, and its title.
pub(crate) struct Group {
    pub title: &'static str,
    pub actions: Vec<(Box<dyn Action>, SharedString)>,
}

/// One action and its words.
fn a(action: impl Action, words: &'static str) -> (Box<dyn Action>, SharedString) {
    (Box::new(action), SharedString::new_static(words))
}

/// One action and its words with its number in them (`{n}`).
fn n(action: impl Action, words: &str, n: usize) -> (Box<dyn Action>, SharedString) {
    // Allocated: the words with the number, once per numbered action each time the list is read.
    (
        Box::new(action),
        words.replace("{n}", &n.to_string()).into(),
    )
}

/// The agent's mode `mode`, as the palette words it ("Agent mode: Plan").
fn mode(action: impl Action, mode: &str) -> (Box<dyn Action>, SharedString) {
    // Allocated: the words with the mode, once per mode each time the list is read.
    let words = s::palette_setting()
        .replace("{what}", s::agent_mode())
        .replace("{value}", mode);
    (Box::new(action), words.into())
}

/// The list, in the interface's language: read again each time the section shows.
pub(crate) fn listed() -> Vec<Group> {
    use alpaa_core::Mode;
    let open = s::does_open_nth();
    let pane = s::pane_go();
    // Allocated: the groups and their actions, read when the section shows or the file is
    // written, never per frame.
    vec![
        Group {
            title: s::keys_group_conversations(),
            actions: vec![
                a(NewConversation, s::new_conversation()),
                a(OpenCreateChoice, s::create_choice_action()),
                a(NextConversation, s::next_conversation()),
                a(PreviousConversation, s::previous_conversation()),
                n(OpenConversation1, open, 1),
                n(OpenConversation2, open, 2),
                n(OpenConversation3, open, 3),
                n(OpenConversation4, open, 4),
                n(OpenConversation5, open, 5),
                n(OpenConversation6, open, 6),
                n(OpenConversation7, open, 7),
                n(OpenConversation8, open, 8),
                n(OpenConversation9, open, 9),
                a(NavigateBack, s::navigate_back()),
                a(NavigateForward, s::navigate_forward()),
                a(NextUnseen, s::next_unseen()),
                a(MarkUnread, alpaa_engine::sections::said::mark_unread()),
                a(RenameConversation, s::rename_conversation()),
                a(RegenerateTitle, s::regenerate_title()),
                a(PinConversation, s::does_pin()),
                a(TrashConversation, s::trash_conversation()),
                a(
                    ExportConversation,
                    alpaa_engine::export::said::export_action(),
                ),
                a(StartFresh, alpaa_engine::fresh::said::fresh_action()),
                a(ForkConversation, alpaa_engine::fork::said::fork_action()),
                a(OpenSideChat, alpaa_engine::side::said::side_title()),
                a(
                    OpenParent,
                    alpaa_engine::subchats::said::subchat_open_parent(),
                ),
                a(ShowTrack, s::does_show_track()),
                a(ToggleConversationTree, s::side_tree_toggle()),
                a(TidyChildren, s::does_tidy_children()),
                a(StopChildren, s::does_stop_children()),
                a(DetachChat, s::does_detach()),
            ],
        },
        Group {
            title: s::keys_group_thread(),
            actions: vec![
                a(FindInThread, s::find_in_thread()),
                a(FindOlder, s::does_find_older()),
                a(FindNewer, s::does_find_newer()),
                a(RecallMessage, alpaa_engine::history::said::recall_action()),
                a(GoToMessage, alpaa_engine::goto::said::goto_action()),
                a(JumpToBottom, s::jump_to_bottom()),
                a(PreviousRequest, s::request_up()),
                a(NextRequest, s::request_down()),
                a(PageUp, s::does_page_up()),
                a(PageDown, s::does_page_down()),
                a(CopyLastReply, s::copy_last_reply()),
                a(CopyMessage, s::copy_message()),
                a(CopySelection, s::does_copy_selection()),
                a(QuoteSelection, s::quote_selection()),
                a(EditLastMessage, s::edit_last_message()),
                a(RegenerateLastReply, s::regenerate_last()),
                a(PreviousVersion, s::previous_branch()),
                a(NextVersion, s::next_branch()),
                a(ShowBranches, s::show_branches()),
                a(TrashBranch, s::trash_branch()),
                a(PreviousImage, s::does_previous_image()),
                a(NextImage, s::does_next_image()),
            ],
        },
        Group {
            title: s::keys_group_composer(),
            actions: vec![
                a(FocusComposer, s::does_focus_composer()),
                a(SendNow, s::does_send_now()),
                a(Stop, s::does_stop()),
                a(StopReply, s::does_stop_reply()),
                a(EditQueued, s::queue_edit_first()),
                a(SendQueuedNow, s::queue_send_first()),
                a(StashDraft, s::stash_draft()),
                a(TakeBackDraft, s::take_back_draft()),
                a(PasteInComposer, s::does_paste()),
                a(UnfoldPastes, s::menu_unfold()),
                a(AttachFiles, s::attach_files()),
                a(AttachEditor, s::attach_editor()),
                a(AttachContext, alpaa_engine::plus::plus_context()),
                a(OpenAddMenu, s::does_add_menu()),
                a(OpenFolderMenu, s::does_folder_menu()),
                a(Dictate, s::dictate()),
                a(DictationSettings, s::does_dictation_settings()),
                a(OpenFile, s::does_open_file()),
                a(RemoveFile, s::does_remove_file()),
                a(MoveFileLeft, s::does_file_left()),
                a(MoveFileRight, s::does_file_right()),
                a(SendComments, s::comments_send_palette()),
            ],
        },
        Group {
            title: s::keys_group_model(),
            actions: vec![
                a(ModelPicker, s::pick_model()),
                a(NextRecentModel, s::recent_model_next()),
                a(PreviousRecentModel, s::recent_model_previous()),
                a(NextModel, s::does_next_model()),
                a(PreviousModel, s::does_previous_model()),
                a(CycleEffort, s::effort_next()),
                a(EffortUp, s::does_effort_up()),
                a(EffortDown, s::does_effort_down()),
                a(CycleSpeed, s::does_next_speed()),
                a(ResetModelOptions, s::does_model_defaults()),
                a(UseReset, alpaa_engine::usage::said::use_reset()),
                a(NextConnector, s::does_next_connector()),
                a(PreviousConnector, s::does_previous_connector()),
                a(FavoriteItem, s::does_favorite()),
            ],
        },
        Group {
            title: s::keys_group_agent(),
            actions: vec![
                a(OpenModeMenu, s::does_mode_menu()),
                a(OpenAgentMenu, s::does_agent_menu()),
                a(ContinueWithPython, alpaa_engine::python::said::enter()),
                a(ContinueWithUsualTools, alpaa_engine::python::said::leave()),
                a(
                    OpenSubagentLimits,
                    alpaa_engine::subchats::limits::said::settings(),
                ),
                mode(ModePlan, s::mode_label(Mode::Plan)),
                mode(ModeSupervised, s::mode_label(Mode::Supervised)),
                mode(ModeEdits, s::mode_label(Mode::Edits)),
                mode(ModeAuto, s::mode_label(Mode::Auto)),
                mode(ModeFull, s::mode_label(Mode::Full)),
                mode(ModeAsSettings, s::mode_as_settings_short()),
                a(RunPlan, alpaa_engine::plus::plan_run()),
                a(AllowApproval, s::does_allow()),
                a(AllowApprovalTurn, s::does_allow_turn()),
                a(DenyApproval, s::does_deny()),
                a(
                    FocusDecisions,
                    alpaa_engine::questions::said::decisions_answer_entry(),
                ),
                a(TakeRecommended, s::does_take_recommended()),
                a(
                    AcceptAllDecisions,
                    alpaa_engine::questions::said::decisions_accept_entry(),
                ),
                a(LeaveDecision, s::does_leave_decision()),
                a(AutoAnswersFlip, s::does_auto_answers()),
                a(SetGoal, alpaa_engine::goal::said::goal_set()),
                a(ShowGoal, alpaa_engine::goal::said::goal_show()),
                a(PauseGoal, alpaa_engine::goal::said::goal_pause_it()),
                a(ResumeGoal, alpaa_engine::goal::said::goal_resume_it()),
                a(ClearGoal, alpaa_engine::goal::said::goal_clear_it()),
                a(ToggleGoal, s::does_toggle_goal()),
                a(ReviewFlip, s::does_review_flip()),
                a(
                    ReviewAsSettings,
                    alpaa_engine::skills::said::review_follow(),
                ),
                a(WebSearchFlip, s::does_web_flip()),
                a(WorkInCopy, alpaa_engine::copies::said::work_in_copy()),
                a(PrepareCopy, s::does_prepare_copy()),
                a(ProjectDevFlip, s::does_project_dev()),
                a(UnreleasedFlip, s::does_unreleased()),
                a(OptimizeInstructions, s::does_optimize()),
            ],
        },
        Group {
            title: s::keys_group_git(),
            actions: vec![
                a(ToggleGit, s::does_git_panel()),
                a(ToggleProgress, s::progress_title()),
                a(ToggleBrowser, s::browser_toggle()),
                a(ToggleBench, alpaa_engine::bench::said::open()),
                a(BrowserWider, s::browser_wider()),
                a(BrowserNarrower, s::browser_narrower()),
                a(BrowserAddress, s::browser_address()),
                a(BrowserReload, s::browser_reload()),
                a(BrowserZoomIn, s::browser_zoom_in()),
                a(BrowserZoomOut, s::browser_zoom_out()),
                a(BrowserZoomReset, s::browser_zoom_reset()),
                a(BrowserPaste, s::menu_paste()),
                a(BrowserUseYours, s::browser_use_yours()),
                a(BrowserUseOwn, s::browser_use_own()),
                a(GitPull, s::git_pull_action()),
                a(GitPush, s::git_push_action()),
                a(WriteCommitMessage, s::git_write_palette()),
                a(ResolveConflicts, s::git_resolve()),
                a(StopResolving, s::git_resolve_stop()),
                a(ToggleGitSync, alpaa_engine::git_sync::said::setting()),
                a(UndoGitSync, alpaa_engine::git_sync::said::undo()),
                a(PushOverGitSync, alpaa_engine::git_sync::said::push_over()),
                a(SwitchCopyRepository, s::git_open_main()),
                a(CreatePullRequest, alpaa_engine::forge::said::pr_create()),
                a(UndoUnusualCommit, s::unusual_undo()),
                a(ShowHeavy, s::heavy_palette()),
                a(ShowUnfinished, s::does_unfinished()),
                a(ToggleWorklist, alpaa_engine::worklists::said::show_panel()),
                a(ToggleRequests, s::requests_show_panel()),
                a(MoveItemUp, s::does_item_up()),
                a(MoveItemDown, s::does_item_down()),
            ],
        },
        Group {
            title: s::keys_group_window(),
            actions: vec![
                a(CommandPalette, s::does_palette()),
                a(ToggleSidebar, s::toggle_sidebar()),
                a(ListWider, s::list_wider()),
                a(ListNarrower, s::list_narrower()),
                a(NextZone, s::does_next_zone()),
                a(PreviousZone, s::does_previous_zone()),
                a(ContextMenu, s::does_context_menu()),
                a(Dismiss, s::does_dismiss()),
                a(Undo, s::undo()),
                a(Redo, s::does_redo()),
                a(ClosePane, s::pane_close()),
                a(ReopenPane, s::does_reopen_pane()),
                n(FocusPane1, pane, 1),
                n(FocusPane2, pane, 2),
                n(FocusPane3, pane, 3),
                n(FocusPane4, pane, 4),
                a(OpenBeside, s::open_beside()),
                a(EvenPanes, s::panes_even()),
                a(FlipPanes, s::does_flip_panes()),
                a(CycleTheme, s::does_next_theme()),
                a(ToggleFullScreen, s::does_full_screen()),
                a(TextLarger, s::does_text_larger()),
                a(TextSmaller, s::does_text_smaller()),
                a(TextReset, s::does_text_reset()),
                a(Quit, s::does_quit()),
            ],
        },
        Group {
            title: s::keys_group_pages(),
            actions: vec![
                a(OpenSettings, s::settings()),
                a(OpenUsage, alpaa_engine::usage::said::title()),
                a(OpenAnalytics, alpaa_engine::tally::said::title()),
                a(
                    AnalyticsByBuild,
                    alpaa_engine::timing::said::palette_by_build(),
                ),
                a(
                    AnalyticsByTokens,
                    alpaa_engine::timing::said::palette_by_tokens(),
                ),
                a(OpenTrash, s::trash()),
                a(EmptyTrash, s::empty_trash()),
                a(TrashSettledNow, s::trash_settled_action()),
                a(OpenMachine, alpaa_engine::machine::said::title()),
                a(EndProcesses, alpaa_engine::machine::said::end_shown()),
                a(ConnectPhone, s::connect_phone()),
                a(ShowEntries, s::entries_show()),
                a(HidePhoneEntry, s::entry_hide_phone()),
                a(ToggleMachineMeter, s::meter_toggle()),
                a(EditKeys, s::edit_keys()),
                a(CopyDiagnostic, s::copy_diagnostic()),
                a(CleanupReport, s::cleanup_report()),
                a(CheckForUpdate, alpaa_engine::update::said::check_now()),
                a(
                    RestartToUpdate,
                    alpaa_engine::update::said::restart_to_update(),
                ),
            ],
        },
        Group {
            title: s::keys_group_lists(),
            actions: vec![
                a(SelectNextItem, s::does_next_item()),
                a(SelectPreviousItem, s::does_previous_item()),
                a(ConfirmItem, s::does_confirm_item()),
                a(ToggleItem, s::does_toggle_item()),
                a(CompleteItem, s::does_complete_item()),
                a(ExpandItem, s::does_expand_item()),
                a(CollapseItem, s::does_collapse_item()),
                a(ExtendNextItem, s::does_extend_next()),
                a(ExtendPreviousItem, s::does_extend_previous()),
                a(EditItem, s::does_edit_item()),
                a(CopyItem, s::does_copy_item()),
                a(DropItem, s::does_drop_item()),
                a(CellLeft, s::does_cell_left()),
                a(CellRight, s::does_cell_right()),
                a(CellUp, s::does_cell_up()),
                a(CellDown, s::does_cell_down()),
                a(ScrollToStart, s::does_to_start()),
                a(ScrollToEnd, s::does_to_end()),
                a(ScrollLeft, s::does_scroll_left()),
                a(ScrollRight, s::does_scroll_right()),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every action a key can reach is listed once: a1pa's own (but those no key can reach, the
    /// settings opened from a panel beside them, the window shown from the Dock, the git panel
    /// opened from a sync's line under the composer), and every other one the window binds.
    #[test]
    fn every_action_a_key_reaches_is_listed_once() {
        let listed: Vec<&str> = listed()
            .iter()
            .flat_map(|g| g.actions.iter().map(|(a, _)| a.name()))
            .collect();
        let mut seen = listed.clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), listed.len(), "an action listed twice");
        // Reached otherwise, or the same as a listed one: the palette's Undo is Undo's own.
        let unreachable = [
            "a1pa::ShowSettings",
            "a1pa::OpenA1pa",
            "a1pa::UndoLast",
            "a1pa::RedoLast",
            "a1pa::OpenGit",
        ];
        for name in gpui::generate_list_of_all_registered_actions().map(|d| d.name) {
            if name.starts_with("a1pa::") && !unreachable.contains(&name) {
                assert!(listed.contains(&name), "{name} is not listed");
            }
        }
        for b in keymap() {
            assert!(listed.contains(&b.action().name()), "{}", b.action().name());
        }
    }
}
