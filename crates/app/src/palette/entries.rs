//! What the palette lists before the messages: every action (with its shortcut), every setting
//! (`settings`), a draft put aside to take back, then every conversation; and, opened empty, a
//! few actions the moment makes likely first (`suggested`).

use alpaa_engine::goal::said as goal_said;
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::palette::Signature;
use alpaa_engine::search::fold;
use alpaa_engine::setting_list::{Change, Setting};
use alpaa_ui::{IconName, ThemeMode};
use gpui::{Action, App, Entity, SharedString};

use crate::actions::*;
use crate::model::{Item, Model};
use crate::strings as s;

pub(super) enum Does {
    Run(Box<dyn Action>),
    Theme(ThemeMode),
    /// The text size, in percent.
    TextScale(u32),
    Language(LanguageChoice),
    Signature(Signature),
    Open(String),
    Import,
    /// A setting's value, set at once.
    Change(Change),
    /// The settings, opened on a setting's section.
    Reveal(Setting),
    /// A server of the user's own to add, from a preset (None: from nothing).
    Server(Option<&'static alpaa_engine::servers::Preset>),
    /// A coding agent of the user's own to add, from a preset.
    Agent(&'static alpaa_engine::agents::Preset),
    /// The ACP registry's agents, read and listed in the settings.
    Registry,
    /// A connector's program as a1pa sees it, shown in its row of the settings (by its id).
    Diagnose(String),
    /// Another model of the conversation's connector, picked as the picker would.
    Pick(alpaa_core::Pick),
    /// The conversation's instructions optimized, on an agent (None: the one offered first),
    /// or the files of the work shown put back (`alpaa_engine::optimize`).
    Optimize(Option<alpaa_core::Pick>),
    OptimizeUndo,
    /// A speed of the model shown (None: normal).
    Speed(Option<String>),
    /// A profile of the shown conversation's agent, by its id (`alpaa_engine::profile`).
    Profile(String),
    /// A preset applied, by its name; the conversation's choice saved as one
    /// (`alpaa_engine::presets`).
    Preset(String),
    SavePreset,
    /// A wake-up of the conversation shown to stop, by its name (`alpaa_engine::wake`).
    StopWake(String),
    /// The background work of the conversation shown (`alpaa_engine::jobs`): a job's output to
    /// show, a job to stop, or every one (None).
    JobOutput(String),
    StopJobs(Option<String>),
    /// A scheduled task made, run now, paused or resumed, removed (`alpaa_engine::schedules`).
    Task(TaskDoes),
    /// One of a1pa's `/` commands (`alpaa_engine::slash`), listed for a query that starts with
    /// `/` and run with the words typed after its name.
    Slash(alpaa_engine::slash::Cmd),
    /// A conversation opened beside those shown (the panes side by side).
    OpenBeside(String),
    /// Another conversation opened on the agent's question waiting there
    /// (`alpaa_engine::questions`).
    Decide(String),
    /// An account out of the automatic switch or back in it, a project tied to a connector or
    /// untied (`alpaa_engine::rotation`).
    Rotation(alpaa_engine::rotation::Gesture),
    /// "Always" on question `k` of set `n` of the conversation shown (`alpaa_engine::questions`).
    Always(u32, usize),
    /// A gesture on the rooms (`alpaa_engine::rooms`).
    Room(alpaa_engine::rooms::gesture::Gesture),
    /// A work list of the project shown, by its id, in its panel; None: a new one
    /// (`alpaa_engine::worklists`).
    Worklist(Option<String>),
    /// A gesture on a work list: run or pause it, export it, import one.
    WorklistDo(WorklistDo),
}

/// What the palette does to a work list. Cloned with the entry that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorklistDo {
    /// List `0` runs (true) or pauses, from the conversation shown.
    Run(String, bool),
    /// List `0` exported as Markdown, through the panel's file dialog.
    Export(String),
    /// A list imported from Markdown, through the panel's file dialog.
    Import,
}

/// What the palette does to the scheduled tasks. Cloned with the entry that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskDoes {
    New,
    /// Opened in place in the settings.
    Edit(String),
    Run(String),
    /// Paused (true) or resumed.
    Pause(String, bool),
    Remove(String),
}

pub(super) struct Entry {
    pub icon: IconName,
    /// Shared with the row that shows it, each frame, rather than copied.
    pub label: SharedString,
    /// The label without case or accents, as it is matched (and a setting's words).
    pub key: String,
    /// What the label and the value say, in both languages: found by these, an entry comes
    /// before those found only by a setting's other words.
    pub strong: String,
    pub shortcut: Option<&'static str>,
    pub does: Does,
    /// Shown only once words are typed (a model to switch to, a speed): the palette opened
    /// empty stays short.
    pub found_only: bool,
}

pub(super) fn entry(
    icon: IconName,
    label: String,
    shortcut: Option<&'static str>,
    does: Does,
) -> Entry {
    Entry {
        icon,
        key: fold(&label),
        strong: fold(&label),
        // Moved in once, when the entries are made.
        label: SharedString::from(label),
        shortcut,
        does,
        found_only: false,
    }
}

/// What the conversation shown allows now, found in the palette as by its buttons and keys
/// (AGENTS.md §3.8): only what would do something.
fn moment(entries: &mut Vec<Entry>, model: &Model, undoable: bool, versions: (bool, bool)) {
    let thread = model.thread();
    let running = thread.is_some_and(|t| t.running());
    // The goal's own gestures, as its line offers them.
    let goal = model
        .current
        .as_deref()
        .and_then(|id| model.meta(id))
        .and_then(|m| m.goal.as_ref());
    if let Some(g) = goal {
        use alpaa_engine::goal::GoalState;
        entries.push(action(
            IconName::Flag,
            goal_said::goal_show(),
            None,
            ShowGoal,
        ));
        match g.state {
            GoalState::On => entries.push(action(
                IconName::Flag,
                goal_said::goal_pause_it(),
                None,
                PauseGoal,
            )),
            GoalState::Paused | GoalState::Blocked => entries.push(action(
                IconName::Flag,
                goal_said::goal_resume_it(),
                None,
                ResumeGoal,
            )),
            GoalState::Done => {}
        }
        entries.push(action(
            IconName::Flag,
            goal_said::goal_clear_it(),
            None,
            ClearGoal,
        ));
    }
    if running {
        entries.push(action(
            IconName::Square,
            s::stop(),
            Some("escape"),
            StopReply,
        ));
    }
    if undoable {
        entries.push(action(
            IconName::Undo,
            s::undo_last(),
            Some("secondary-shift-z"),
            UndoLast,
        ));
    }
    // The branch pushed, with no pull request: one written by a model.
    if let Some(repo) = model.repo()
        && let Some(alpaa_engine::git::Probe::Repo(status)) = &repo.probe
        && crate::git_panel::GitPanel::pr_offered(status, repo)
    {
        entries.push(action(
            IconName::GitPullRequest,
            alpaa_engine::forge::said::pr_create(),
            None,
            CreatePullRequest,
        ));
    }
    // The git panel's repository in conflict: a model resolves them, or stops doing so.
    if let Some(repo) = model.repo() {
        if repo.resolve.as_ref().is_some_and(crate::model::resolving) {
            entries.push(action(
                IconName::Square,
                s::git_resolve_stop(),
                None,
                StopResolving,
            ));
        } else if repo
            .busy
            .as_ref()
            .is_none_or(|op| *op == alpaa_engine::git::Op::Fetch)
            && matches!(&repo.probe, Some(alpaa_engine::git::Probe::Repo(st)) if st.conflicts() > 0)
        {
            entries.push(action(
                IconName::Sparkles,
                s::git_resolve(),
                None,
                ResolveConflicts,
            ));
        }
    }
    // A foot row hidden: what shows it again.
    let engine = &model.engine;
    if engine.entry_hidden(alpaa_engine::config::ENTRY_PHONE) {
        entries.push(action(IconName::Eye, s::entries_show(), None, ShowEntries));
    }
    // The phone's row or icon shows: hidden from the keyboard too.
    let p = &model.phones;
    if p.loaded && p.hosting && !engine.entry_hidden(alpaa_engine::config::ENTRY_PHONE) {
        entries.push(action(
            IconName::EyeOff,
            s::entry_hide_phone(),
            None,
            HidePhoneEntry,
        ));
    }
    if !model.queue().is_empty() {
        entries.push(action(
            IconName::Pencil,
            s::queue_edit_first(),
            None,
            EditQueued,
        ));
        entries.push(action(
            IconName::ArrowUp,
            s::queue_send_first(),
            None,
            SendQueuedNow,
        ));
    }
    let items = thread.map_or(&[][..], |t| &t.items[..]);
    // A window around an old message (a search) holds no last message: those wait for the end.
    let at_end = !thread.is_some_and(|t| t.windowed());
    if at_end && items.iter().any(|i| matches!(i, Item::User { .. })) {
        entries.push(action(
            IconName::Pencil,
            s::edit_last_message(),
            None,
            EditLastMessage,
        ));
    }
    if at_end && !running && crate::model::last_question(items).is_some() {
        entries.push(action(
            IconName::RefreshCw,
            s::regenerate_last(),
            None,
            RegenerateLastReply,
        ));
    }
    if !items.is_empty() {
        entries.push(action(
            IconName::ArrowDown,
            s::jump_to_bottom(),
            None,
            JumpToBottom,
        ));
    }
    // Any message, from the thread's cursor (else the newest): not only the last reply.
    if items
        .iter()
        .any(|i| matches!(i, Item::User { .. } | Item::Agent { .. }))
    {
        entries.push(action(IconName::Copy, s::copy_message(), None, CopyMessage));
    }
    // A message's other versions (branches), each way only where one is.
    let (older, newer) = versions;
    if older {
        entries.push(action(
            IconName::ChevronLeft,
            s::previous_branch(),
            None,
            PreviousVersion,
        ));
    }
    if newer {
        entries.push(action(
            IconName::ChevronRight,
            s::next_branch(),
            None,
            NextVersion,
        ));
    }
    if model.connectors.len() > 1 {
        entries.push(action(
            IconName::User,
            s::switch_account(),
            Some("secondary-/"),
            ModelPicker,
        ));
    }
    optimize(entries, model);
}

/// "Optimize the instructions", where the conversation shown has some: on the agent offered
/// first (without one, the gesture says how to get one), then on each other one (found by their
/// name only); and the files of a work put back.
fn optimize(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::optimize::said;
    let Some(i) = model.instructions() else {
        return;
    };
    if !i.files.is_empty() {
        let (first, others) = match i.agents.split_first() {
            Some((first, others)) => (Some(first), others),
            None => (None, &[][..]),
        };
        let weight = i
            .files
            .iter()
            .max_by_key(|f| f.bytes)
            .map(said::weight)
            .unwrap_or_default();
        let mut e = entry(
            IconName::FileText,
            // Allocated: the label with what the files weigh, once per palette.
            format!("{} ({weight})", said::optimize()),
            None,
            // Copied: the entry keeps the agent it starts.
            Does::Optimize(first.map(|a| a.pick.clone())),
        );
        // Found by the action's words, not by the size's.
        e.key = fold(said::optimize());
        e.strong = fold(said::optimize());
        entries.push(e);
        for a in others {
            let mut e = entry(
                IconName::FileText,
                said::optimize_with().replace("{agent}", &a.label),
                None,
                // Copied: the entry keeps the agent it starts.
                Does::Optimize(Some(a.pick.clone())),
            );
            e.found_only = true;
            entries.push(e);
        }
    }
    if i.kept {
        entries.push(entry(
            IconName::FileText,
            said::optimize_undo().to_string(),
            None,
            Does::OptimizeUndo,
        ));
    }
}

/// The work lists' panel shown or hidden, a new list, and each list of the project shown
/// (`alpaa_engine::worklists`), found by their words.
fn worklists(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::worklists::said;
    entries.push(action(
        IconName::ListPlus,
        said::show_panel(),
        Some(crate::worklist_panel::TOGGLE_KEYS),
        ToggleWorklist,
    ));
    entries.push(entry(
        IconName::Plus,
        said::new_list().to_string(),
        None,
        Does::Worklist(None),
    ));
    let folders = model
        .current
        .as_deref()
        .and_then(|id| model.meta(id))
        .map_or(&[][..], |m| &m.folders[..]);
    for l in alpaa_engine::worklists::lists_for(&model.worklists, folders, &model.projects) {
        entries.push(entry(
            IconName::ListPlus,
            said::show_list().replace("{title}", &l.title),
            None,
            // Copied: the entry keeps the list it shows.
            Does::Worklist(Some(l.id.clone())),
        ));
        // Run or pause it, as its panel's main button does; export it.
        let (icon, words) = if l.running {
            (IconName::Pause, said::palette_pause())
        } else {
            (IconName::Play, said::palette_run())
        };
        entries.push(entry(
            icon,
            words.replace("{title}", &l.title),
            None,
            // Copied: the entry keeps the list it acts on.
            Does::WorklistDo(WorklistDo::Run(l.id.clone(), !l.running)),
        ));
        entries.push(entry(
            IconName::FileText,
            said::palette_export().replace("{title}", &l.title),
            None,
            // Copied: the entry keeps the list it exports.
            Does::WorklistDo(WorklistDo::Export(l.id.clone())),
        ));
    }
    entries.push(entry(
        IconName::FileText,
        said::import().to_string(),
        None,
        Does::WorklistDo(WorklistDo::Import),
    ));
}

fn action(
    icon: IconName,
    label: &str,
    shortcut: Option<&'static str>,
    action: impl Action,
) -> Entry {
    entry(
        icon,
        label.to_string(),
        shortcut,
        Does::Run(Box::new(action)),
    )
}

/// An entry found by more words than its label (both languages, without accents).
fn found_by(mut e: Entry, words: &str) -> Entry {
    e.key.push(' ');
    e.key.push_str(words);
    e
}

/// The entries, in their order: actions first, conversations after. `undoable`: the window
/// offers an undo now. `folded`: the composer holds a folded paste.
pub(super) fn entries(
    model: &Entity<Model>,
    undoable: bool,
    versions: (bool, bool),
    folded: bool,
    cx: &App,
) -> Vec<Entry> {
    let mut entries = vec![
        action(
            IconName::Plus,
            s::new_conversation(),
            Some("secondary-n"),
            NewConversation,
        ),
        action(
            IconName::Sparkles,
            s::pick_model(),
            Some("secondary-/"),
            ModelPicker,
        ),
        action(
            IconName::Gauge,
            s::effort_next(),
            Some(crate::composer::EFFORT_KEYS),
            CycleEffort,
        ),
        action(
            IconName::Sparkles,
            s::recent_model_next(),
            Some(crate::composer::NEXT_MODEL_KEYS),
            NextRecentModel,
        ),
        action(
            IconName::Sparkles,
            s::recent_model_previous(),
            Some(crate::composer::PREVIOUS_MODEL_KEYS),
            PreviousRecentModel,
        ),
        action(
            IconName::Pencil,
            s::rename_conversation(),
            Some("f2"),
            RenameConversation,
        ),
        action(
            IconName::Sparkles,
            s::regenerate_title(),
            None,
            RegenerateTitle,
        ),
        action(
            IconName::Search,
            alpaa_engine::side::said::side_title(),
            Some("secondary-shift-j"),
            OpenSideChat,
        ),
        // The goal: set one; with one, open, pause or resume it, clear it.
        action(IconName::Flag, goal_said::goal_set(), None, SetGoal),
        {
            let model = model.read(cx);
            let pinned = model
                .current
                .as_deref()
                .and_then(|id| model.family_of(id))
                .is_some_and(|f| f.pinned.is_some());
            action(
                if pinned {
                    IconName::PinOff
                } else {
                    IconName::Pin
                },
                if pinned {
                    s::unpin_conversation()
                } else {
                    s::pin_conversation()
                },
                Some("secondary-shift-p"),
                PinConversation,
            )
        },
        action(
            IconName::Trash,
            s::trash_conversation(),
            Some("secondary-shift-backspace"),
            TrashConversation,
        ),
        action(
            IconName::Search,
            s::find_in_thread(),
            Some("secondary-f"),
            FindInThread,
        ),
        action(
            IconName::Paperclip,
            s::attach_files(),
            Some(crate::actions::ATTACH_KEYS),
            AttachFiles,
        ),
        action(
            IconName::FileText,
            s::attach_editor(),
            Some(crate::actions::EDITOR_KEYS),
            AttachEditor,
        ),
        action(
            IconName::Mic,
            s::dictate(),
            Some(crate::composer::DICTATE_KEYS),
            Dictate,
        ),
        action(
            IconName::MessageSquare,
            alpaa_engine::plus::plus_context(),
            None,
            AttachContext,
        ),
        action(
            IconName::Plus,
            alpaa_engine::plus::plus_title(),
            Some(crate::composer::PLUS_KEYS),
            OpenAddMenu,
        ),
        action(
            IconName::FolderOpen,
            alpaa_engine::plus::plus_folder(),
            Some(crate::composer::FOLDER_KEYS),
            OpenFolderMenu,
        ),
        action(IconName::Copy, s::copy_diagnostic(), None, CopyDiagnostic),
        action(IconName::Check, s::cleanup_report(), None, CleanupReport),
        action(
            IconName::Copy,
            s::copy_last_reply(),
            Some("secondary-shift-c"),
            CopyLastReply,
        ),
        action(
            IconName::TextQuote,
            s::quote_selection(),
            Some(QUOTE_KEYS),
            alpaa_ui::markdown::QuoteSelection,
        ),
        action(
            IconName::ArrowDown,
            s::next_conversation(),
            Some("ctrl-tab"),
            NextConversation,
        ),
        action(
            IconName::ArrowUp,
            s::previous_conversation(),
            Some("ctrl-shift-tab"),
            PreviousConversation,
        ),
        action(
            IconName::GitBranch,
            s::git(),
            Some("secondary-shift-g"),
            ToggleGit,
        ),
        action(
            IconName::Sparkles,
            s::git_write_palette(),
            Some(crate::git_panel::WRITE_MESSAGE_KEYS),
            WriteCommitMessage,
        ),
        action(IconName::ArrowDown, s::git_pull_action(), None, GitPull),
        action(IconName::ArrowUp, s::git_push_action(), None, GitPush),
        action(
            IconName::Sparkles,
            s::memory(),
            Some("secondary-shift-m"),
            OpenMemory,
        ),
        action(IconName::Trash, s::trash(), None, OpenTrash),
        // Found by the file's name and the words people use for keys, in both languages.
        found_by(
            action(IconName::Settings, s::edit_keys(), None, EditKeys),
            "keys.toml touches raccourcis clavier keymap keybindings shortcuts keyboard",
        ),
        action(IconName::Smartphone, s::connect_phone(), None, ConnectPhone),
        action(
            IconName::Settings,
            s::settings(),
            Some("secondary-,"),
            OpenSettings,
        ),
        found_by(
            action(
                IconName::ChartColumn,
                alpaa_engine::tally::said::title(),
                None,
                OpenAnalytics,
            ),
            alpaa_engine::tally::said::FOUND_BY,
        ),
        found_by(
            action(
                IconName::ChartColumn,
                alpaa_engine::timing::said::palette_by_build(),
                None,
                AnalyticsByBuild,
            ),
            alpaa_engine::tally::said::FOUND_BY,
        ),
        found_by(
            action(
                IconName::ChartColumn,
                alpaa_engine::timing::said::palette_by_tokens(),
                None,
                AnalyticsByTokens,
            ),
            alpaa_engine::tally::said::FOUND_BY,
        ),
        found_by(
            action(
                IconName::Gauge,
                alpaa_engine::usage::said::title(),
                Some("secondary-shift-u"),
                OpenUsage,
            ),
            alpaa_engine::usage::said::FOUND_BY,
        ),
        action(
            IconName::PanelLeft,
            s::toggle_sidebar(),
            Some("secondary-b"),
            ToggleSidebar,
        ),
        action(
            IconName::ChevronLeft,
            s::navigate_back(),
            Some("alt-left"),
            NavigateBack,
        ),
        action(
            IconName::ChevronRight,
            s::navigate_forward(),
            Some("alt-right"),
            NavigateForward,
        ),
        action(
            IconName::Pencil,
            s::stash_draft(),
            Some("secondary-s"),
            StashDraft,
        ),
    ];
    moment(&mut entries, model.read(cx), undoable, versions);
    entries.extend(super::settings::setting_entries(
        &model.read(cx).engine.config(),
    ));
    // At a limit a banked reset lifts: spending one is found by its words too.
    if crate::thread::resettable(model.read(cx)).is_some() {
        entries.insert(
            1,
            action(
                IconName::RefreshCw,
                alpaa_engine::usage::said::use_reset(),
                None,
                UseReset,
            ),
        );
    }
    if model.read(cx).engine.stash_count() > 0 {
        entries.insert(
            1,
            action(IconName::Pencil, s::take_back_draft(), None, TakeBackDraft),
        );
    }
    // Listed only when it leads somewhere: a conversation of the list marked, other than the one
    // shown.
    let m = model.read(cx);
    let elsewhere = m
        .list
        .iter()
        .filter(|c| c.trashed.is_none() && m.current.as_deref() != Some(c.id.as_str()));
    // The review comments of the conversation shown, while it has some.
    if m.current
        .as_deref()
        .is_some_and(|id| !m.comments(id).is_empty())
    {
        entries.push(action(
            IconName::MessageSquare,
            s::comments_send_palette(),
            None,
            SendComments,
        ));
    }
    // The conversation shown marked unread, while it is not marked already.
    if m.current
        .as_deref()
        .is_some_and(|id| m.seen.of(id).is_none())
    {
        entries.push(action(
            IconName::Mail,
            alpaa_engine::sections::said::mark_unread(),
            None,
            MarkUnread,
        ));
    }
    if m.seen.first(elsewhere.map(|c| c.id.as_str())).is_some() {
        entries.insert(
            1,
            action(
                IconName::Check,
                s::next_unseen(),
                Some(NEXT_UNSEEN_KEYS),
                NextUnseen,
            ),
        );
    }
    if folded {
        entries.insert(
            1,
            action(IconName::ChevronDown, s::menu_unfold(), None, UnfoldPastes),
        );
    }
    // The track of the conversation shown (`subchats::track`): its children and what applies to
    // them, and on a child, who started it.
    {
        use alpaa_engine::subchats::{said, track};
        let m = model.read(cx);
        if let Some(id) = m.current.as_deref() {
            let children = crate::composer::children_of(m, id);
            let states = || children.iter().map(|(_, s)| *s);
            if !children.is_empty() {
                entries.push(action(
                    IconName::MessageSquare,
                    track::track_title(),
                    None,
                    ShowTrack,
                ));
            }
            if states().any(|s| s == track::State::AtRest) {
                entries.push(action(
                    IconName::Archive,
                    track::track_tidy(),
                    None,
                    TidyChildren,
                ));
            }
            if states().any(|s| {
                matches!(
                    s,
                    track::State::Working | track::State::Waiting | track::State::Below
                )
            }) {
                entries.push(action(
                    IconName::Stop,
                    track::track_stop_all(),
                    None,
                    StopChildren,
                ));
            }
            // A child, or one of its branches: who started its family.
            if track::launcher(&m.list, id).is_some() {
                entries.push(action(
                    IconName::MessageSquare,
                    said::subchat_open_parent(),
                    None,
                    OpenParent,
                ));
                entries.push(action(
                    IconName::LogOut,
                    track::track_detach(),
                    None,
                    DetachChat,
                ));
            }
        }
    }
    super::agent::add(&mut entries, model.read(cx));
    super::rooms::add(&mut entries, model.read(cx));
    worklists(&mut entries, model.read(cx));
    super::models::add(&mut entries, model.read(cx));
    // The switch's rotation and the project's account, found by their words alone.
    {
        let m = model.read(cx);
        let folder = m
            .current
            .as_ref()
            .and_then(|id| m.meta(id))
            .and_then(|meta| meta.folders.first());
        let offered = alpaa_engine::rotation::offered(
            &m.engine.config(),
            &m.projects,
            folder.map(|f| f.as_path()),
        );
        entries.extend(offered.into_iter().map(|o| Entry {
            found_only: true,
            ..entry(
                IconName::RefreshCw,
                o.label,
                None,
                Does::Rotation(o.gesture),
            )
        }));
    }
    // The field's `/` commands, from the one registry: found by their names alone (`slash`).
    entries.extend(alpaa_engine::slash::Cmd::all().map(|cmd| Entry {
        found_only: true,
        ..entry(
            IconName::ChevronRight,
            cmd.about().to_string(),
            None,
            Does::Slash(cmd),
        )
    }));
    // The panes side by side: the active one closed, and each one by its number.
    let (panes, wide_top) = {
        let panes = &model.read(cx).panes;
        (panes.len(), panes.wide_top)
    };
    if panes > 1 {
        entries.push(action(
            IconName::X,
            s::pane_close(),
            Some(CLOSE_PANE_KEYS),
            ClosePane,
        ));
        entries.push(action(IconName::Columns, s::panes_even(), None, EvenPanes));
        if panes == 3 {
            // The other row than the one the lone pane is on.
            let words = if wide_top {
                s::pane_alone_bottom()
            } else {
                s::pane_alone_top()
            };
            entries.push(action(IconName::Columns, words, None, FlipPanes));
        }
        let go: [Box<dyn Action>; 4] = [
            Box::new(FocusPane1),
            Box::new(FocusPane2),
            Box::new(FocusPane3),
            Box::new(FocusPane4),
        ];
        for (n, does) in go.into_iter().enumerate().take(panes) {
            entries.push(entry(
                IconName::Columns,
                s::pane_go().replace("{n}", &(n + 1).to_string()),
                Some(PANE_KEYS[n]),
                Does::Run(does),
            ));
        }
    }
    let families = model.read(cx).families();
    for f in &families {
        let title = if f.latest.title.is_empty() {
            s::untitled().to_string()
        } else {
            f.latest.title.clone()
        };
        entries.push(entry(
            IconName::ChevronRight,
            title,
            None,
            Does::Open(f.latest.id.clone()),
        ));
    }
    // Each conversation beside those shown, found by its words: the palette opened empty stays
    // short.
    for f in &families {
        let title = if f.latest.title.is_empty() {
            s::untitled()
        } else {
            f.latest.title.as_str()
        };
        entries.push(Entry {
            found_only: true,
            ..entry(
                IconName::Columns,
                s::open_beside_of().replace("{title}", title),
                None,
                Does::OpenBeside(f.latest.id.clone()),
            )
        });
    }
    entries
}
