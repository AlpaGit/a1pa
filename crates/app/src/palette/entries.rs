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
    OpenBranch(super::branches::Branch),
    Import,
    /// A setting's value, set at once.
    Change(Change),
    /// The order the connectors that make images are asked in, set at once (empty: automatic).
    ImageOrder(Vec<String>),
    /// The settings, opened on a setting's section.
    Reveal(Setting),
    /// The settings, a ready-made agent opened in its card.
    Ready(alpaa_engine::ready::Agent),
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
    /// Rules a project keeps in one tool only, added to their shared files
    /// (`alpaa_engine::tool_rules`).
    AddRules(Vec<alpaa_engine::tool_rules::ToolRule>),
    /// A speed of the model shown (None: normal).
    Speed(Option<String>),
    /// The plan of the conversation shown carried out in another mode its agent works in.
    RunPlanIn(alpaa_core::Mode),
    /// A profile of the shown conversation's agent, by its id (`alpaa_engine::profile`).
    Profile(String),
    /// A preset applied, by its name; the conversation's choice saved as one
    /// (`alpaa_engine::presets`).
    Preset(String),
    SavePreset,
    /// A wake-up of the conversation shown to stop, by its name (`alpaa_engine::wake`).
    StopWake(String),
    /// A wake-up of the conversation shown to pause (true) or resume (false), by its name.
    PauseWake(String, bool),
    /// A folder opened with the system's file manager (a working copy left behind).
    Folder(std::path::PathBuf),
    /// The shown conversation's folder opened in an editor installed (`alpaa_engine::editors`).
    Editor(&'static alpaa_engine::editors::Editor),
    /// The background work of the conversation shown (`alpaa_engine::jobs`): a job's output to
    /// show, a job to stop, or every one (None).
    JobOutput(String),
    StopJobs(Option<String>),
    /// A script of the shown conversation's project run, stopped, or its output shown in the git
    /// panel (`alpaa_engine::scripts`).
    Script(ScriptDoes),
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
    /// A permanent model redirect toggled on or off (`alpaa_engine::redirect`).
    Redirect(alpaa_engine::redirect::RedirectChange),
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

/// What the palette does to a script, by its name. Cloned with the entry that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptDoes {
    Start(String),
    Stop(String),
    /// Its output, shown under its row in the git panel.
    Output(String),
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
            Some("secondary-z"),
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
        let syncing = repo.syncing.is_some();
        let sync_resolves = matches!(
            repo.syncing,
            Some(alpaa_engine::git_sync::Syncing::Resolving { .. })
        );
        let sync_works = matches!(
            repo.syncing,
            Some(alpaa_engine::git_sync::Syncing::Phase(
                alpaa_engine::git::Phase::Pulling | alpaa_engine::git::Phase::Pushing
            ))
        );
        if repo.resolve.as_ref().is_some_and(crate::model::resolving) {
            entries.push(action(
                IconName::Square,
                s::git_resolve_stop(),
                None,
                StopResolving,
            ));
        } else if sync_resolves
            || sync_works
            || (repo.busy.as_ref() == Some(&alpaa_engine::git::Op::Integrate)
                && repo.syncing.is_none())
        {
            // A sync at work stops whole, at the step it is at.
            entries.push(action(
                IconName::Square,
                alpaa_engine::git_sync::said::stop(),
                None,
                StopResolving,
            ));
        } else if repo
            .busy
            .as_ref()
            .is_none_or(|op| *op == alpaa_engine::git::Op::Fetch)
            && !syncing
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
    // The sync after each commit in the git panel's repository (one that syncs by itself: not a
    // working copy of a1pa's, nor the home folder): turned on or off.
    if let Some(folder) = model.folder()
        && let Some(repo) = model.repos.get(&folder)
        && matches!(&repo.probe, Some(alpaa_engine::git::Probe::Repo(st))
            if st.remote && !alpaa_engine::git_sync::is_home(&st.root))
        && !model
            .current
            .as_deref()
            .and_then(|id| model.meta(id))
            .and_then(|meta| meta.in_copy())
            .is_some_and(|copy| folder.starts_with(&copy.path))
    {
        use alpaa_engine::git_sync::said;
        let label = match model.sync_on(&folder) {
            true => said::stop_syncing(),
            false => said::setting(),
        };
        entries.push(action(IconName::RefreshCw, label, None, ToggleGitSync));
    }
    // The copy and its main repository are view-only choices, also reachable from the palette.
    if let Some((_, main)) = model.copy_repository_target() {
        let label = if main {
            s::git_open_main()
        } else {
            s::git_return_copy()
        };
        entries.push(action(
            IconName::GitBranch,
            label,
            None,
            SwitchCopyRepository,
        ));
    }
    // A copy can show its main repository's result too; its actions target that result.
    if let Some(repo) = model.repo() {
        use alpaa_engine::git_sync::said;
        let free = !crate::git_panel::GitPanel::synced_busy(repo, &model.repos);
        if let Some(end) = repo.synced.as_deref().filter(|_| free) {
            if end.undo.is_some() {
                entries.push(action(IconName::Undo, said::undo(), None, UndoGitSync));
            }
            if crate::git_panel::GitPanel::rewritten_over(repo, &model.repos).is_some() {
                entries.push(action(
                    IconName::ArrowUp,
                    said::push_over(),
                    None,
                    PushOverGitSync,
                ));
            }
        }
    }
    // What turns left heavy in the git panel's repository, and its last commit when unusual.
    if let Some(repo) = model.repo()
        && let Some(w) = repo.weighed.as_ref()
    {
        if !w.rows.is_empty() || w.kept > 0 {
            entries.push(action(IconName::Trash, s::heavy_palette(), None, ShowHeavy));
        }
        // As its line offers it: not dismissed, nor while an action runs in the repository.
        let free = repo
            .busy
            .as_ref()
            .is_none_or(|op| *op == alpaa_engine::git::Op::Fetch);
        let offered = w
            .unusual
            .as_ref()
            .is_some_and(|u| !model.unusual_dismissed.contains(&u.oid));
        if offered && free {
            entries.push(action(
                IconName::Undo,
                s::unusual_undo(),
                None,
                UndoUnusualCommit,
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
    // The machine's processors and memory at the foot of the list, one way or the other.
    let (icon, label) = match engine.entry_hidden(alpaa_engine::config::ENTRY_MACHINE) {
        true => (IconName::Eye, s::meter_show()),
        false => (IconName::EyeOff, s::meter_hide()),
    };
    entries.push(found_by(
        action(icon, label, None, ToggleMachineMeter),
        s::METER_FOUND_BY,
    ));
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
    if items.iter().any(|i| matches!(i, Item::User { .. })) {
        entries.push(action(
            IconName::ArrowUp,
            s::request_up(),
            Some(crate::thread::REQUEST_UP_KEYS),
            PreviousRequest,
        ));
        entries.push(action(
            IconName::ArrowDown,
            s::request_down(),
            Some(crate::thread::REQUEST_DOWN_KEYS),
            NextRequest,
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
    tool_rules(entries, model);
    // A copy of the repository for the conversation shown (`alpaa_engine::copies`), its setup
    // held for the user's word, and the copies left behind with work in them.
    if model.copy_offered(model.current.as_deref()) {
        entries.push(action(
            IconName::GitBranch,
            alpaa_engine::copies::said::work_in_copy(),
            None,
            WorkInCopy,
        ));
    }
    if model.copy_held(model.current.as_deref()) {
        entries.push(action(
            IconName::GitBranch,
            alpaa_engine::copies::said::prepare(),
            None,
            PrepareCopy,
        ));
    }
    // The conversation's folder in each editor installed, its project's first.
    if let Some(first) = model.folders().first() {
        for editor in model.editors_for(Some(model.projects.of(first)), false) {
            entries.push(entry(
                IconName::ExternalLink,
                s::open_in().replace("{name}", editor.name),
                None,
                Does::Editor(editor),
            ));
        }
    }
    for left in model.engine.left_copies() {
        entries.push(entry(
            IconName::FolderOpen,
            alpaa_engine::copies::said::left_line(&left),
            None,
            Does::Folder(left),
        ));
    }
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

/// The rules the conversation's folders keep in one tool only, that their shared file does not
/// say yet (`alpaa_engine::tool_rules`): all at once when there are several, and each, found by
/// its words then.
fn tool_rules(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::tool_rules::said;
    let Some(rules) = model.instructions().map(|i| &i.rules) else {
        return;
    };
    if rules.len() > 1 {
        entries.push(entry(
            IconName::FileText,
            said::add_all(rules.len()),
            None,
            // Copied: the entry keeps the rules it adds.
            Does::AddRules(rules.clone()),
        ));
    }
    for r in rules {
        let mut e = entry(
            IconName::FileText,
            said::add_one(r),
            None,
            // Copied: the entry keeps the rule it adds.
            Does::AddRules(vec![r.clone()]),
        );
        e.found_only = rules.len() > 1;
        entries.push(e);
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
    entries.push(action(
        IconName::Mail,
        s::requests_show_panel(),
        Some(crate::requests_panel::TOGGLE_KEYS),
        ToggleRequests,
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
        // Run, resume or pause it, as its panel's main button does; export it.
        let (icon, words) = match (l.running, l.led()) {
            (true, _) => (IconName::Pause, said::palette_pause()),
            (false, true) => (IconName::Play, said::palette_resume()),
            (false, false) => (IconName::Play, said::palette_run()),
        };
        // Allocated: each entry's words, once per opening of the palette.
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

/// Starting fresh from the conversation shown, or forking it, when it holds something and is no
/// room; the conversations of a fresh start it links, each opened (`alpaa_engine::fresh`,
/// `alpaa_engine::fork`).
fn fresh(entries: &mut Vec<Entry>, model: &Model) {
    use alpaa_engine::fresh::said as w;
    let Some(id) = model.current.as_deref() else {
        return;
    };
    let count = model.threads.get(id).and_then(|t| t.count);
    if model
        .meta(id)
        .is_some_and(|m| alpaa_engine::fresh::offered(m, count))
    {
        entries.push(action(
            IconName::MessageSquarePlus,
            w::fresh_action(),
            None,
            StartFresh,
        ));
    }
    if model
        .meta(id)
        .is_some_and(|m| alpaa_engine::fork::offered(m, count))
    {
        entries.push(action(
            IconName::GitBranch,
            alpaa_engine::fork::said::fork_action(),
            None,
            ForkConversation,
        ));
    }
    let from = model
        .meta(id)
        .and_then(|m| m.carries_on.as_deref())
        .and_then(|from| model.meta(from))
        .filter(|m| m.trashed.is_none());
    for (to, words) in [
        (from, w::fresh_open_from()),
        (model.next_fresh(id), w::fresh_open_next()),
    ] {
        if let Some(m) = to {
            // Allocated: the entry owns its label and the id it opens.
            entries.push(entry(
                IconName::MessageSquare,
                words.to_string(),
                None,
                Does::Open(m.id.clone()),
            ));
        }
    }
}

/// An entry found by more words than its label (both languages, without accents).
fn found_by(mut e: Entry, words: &str) -> Entry {
    e.key.push(' ');
    e.key.push_str(words);
    e
}

/// The entries, in their order: actions first, conversations after. `offers`: what the window
/// offers now (an undo, a redo, a pane to open again). `folded`: the composer holds a folded paste.
pub(super) fn entries(
    model: &Entity<Model>,
    offers: &super::gestures::Offers,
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
            IconName::Plus,
            s::create_choice_action(),
            None,
            OpenCreateChoice,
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
            IconName::Eye,
            s::progress_title(),
            Some(crate::progress_panel::TOGGLE_KEYS),
            ToggleProgress,
        ),
        action(
            IconName::Link,
            s::browser_toggle(),
            Some(crate::browser_panel::TOGGLE_KEYS),
            ToggleBrowser,
        ),
        action(
            IconName::Columns,
            s::browser_wider(),
            Some("secondary-alt-right"),
            BrowserWider,
        ),
        action(
            IconName::Columns,
            s::browser_narrower(),
            Some("secondary-alt-left"),
            BrowserNarrower,
        ),
        action(
            IconName::Link,
            s::browser_use_yours(),
            None,
            BrowserUseYours,
        ),
        action(IconName::Link, s::browser_use_own(), None, BrowserUseOwn),
        action(
            IconName::Columns,
            alpaa_engine::bench::said::open(),
            Some(crate::bench_panel::TOGGLE_KEYS),
            ToggleBench,
        ),
        action(
            IconName::Sparkles,
            s::git_write_palette(),
            Some(crate::git_panel::WRITE_MESSAGE_KEYS),
            WriteCommitMessage,
        ),
        action(IconName::ArrowDown, s::git_pull_action(), None, GitPull),
        action(IconName::ArrowUp, s::git_push_action(), None, GitPush),
        action(IconName::Trash, s::trash(), None, OpenTrash),
        action(IconName::Trash, s::empty_trash(), None, EmptyTrash),
        action(
            IconName::Archive,
            s::trash_settled_action(),
            None,
            TrashSettledNow,
        ),
        found_by(
            action(
                IconName::Server,
                alpaa_engine::machine::said::title(),
                None,
                OpenMachine,
            ),
            alpaa_engine::machine::said::FOUND_BY,
        ),
        found_by(
            action(
                IconName::Stop,
                alpaa_engine::machine::said::end_shown(),
                None,
                EndProcesses,
            ),
            alpaa_engine::machine::said::FOUND_BY,
        ),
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
        action(IconName::PanelLeft, s::list_wider(), None, ListWider),
        action(IconName::PanelLeft, s::list_narrower(), None, ListNarrower),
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
        action(
            IconName::Clock,
            alpaa_engine::history::said::recall_action(),
            Some(RECALL_KEYS),
            RecallMessage,
        ),
    ];
    if model.read(cx).current.is_some() {
        entries.push(action(
            IconName::Search,
            alpaa_engine::goto::said::goto_action(),
            Some(GOTO_KEYS),
            GoToMessage,
        ));
        entries.push(action(
            IconName::Download,
            alpaa_engine::export::said::export_action(),
            None,
            ExportConversation,
        ));
    }
    fresh(&mut entries, model.read(cx));
    moment(&mut entries, model.read(cx), offers.undo, versions);
    super::gestures::gestures(&mut entries, offers);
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
    // A newer version in place: restarting on it, near the top; else, where this build updates
    // itself, a look for one (`alpaa_engine::update`).
    {
        use alpaa_engine::update::{Update, said};
        match model.read(cx).engine.update() {
            Update::Ready { .. } => entries.insert(
                1,
                action(
                    IconName::RefreshCw,
                    said::restart_to_update(),
                    None,
                    RestartToUpdate,
                ),
            ),
            Update::Quiet | Update::Unavailable { .. } => {}
            _ => entries.push(action(
                IconName::RefreshCw,
                said::check_now(),
                None,
                CheckForUpdate,
            )),
        }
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
                    IconName::ChevronDown,
                    s::side_tree_toggle(),
                    None,
                    ToggleConversationTree,
                ));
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
            if m.launcher(id).is_some() {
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
        // Existing permanent model redirects: toggle on or off by their words.
        let cfg = m.engine.config();
        for rule in &cfg.redirects {
            let from = alpaa_engine::redirect::source_label(&rule.from, s::demo());
            let to = alpaa_engine::redirect::target_label(rule, &m.connectors, s::demo());
            let tpl = if rule.enabled {
                alpaa_engine::redirect::said::palette_disable()
            } else {
                alpaa_engine::redirect::said::palette_enable()
            };
            entries.push(Entry {
                found_only: true,
                ..entry(
                    IconName::RefreshCw,
                    tpl.replace("{from}", &from).replace("{to}", &to),
                    None,
                    Does::Redirect(alpaa_engine::redirect::RedirectChange::SetEnabled {
                        // Cloned: the palette entry owns the rule key.
                        from: rule.from.clone(),
                        enabled: !rule.enabled,
                    }),
                )
            });
        }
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
    let m = model.read(cx);
    // Borrowed track index and family views, built once when the palette opens so opening the
    // palette on thousands of conversations never clones `Meta` records.
    let tracks = alpaa_engine::subchats::track::Tracks::new(&m.list);
    let (top, attached) = crate::family::split_with_tracks(&m.list, &tracks, |id| m.meta(id));
    for f in top.iter().chain(&attached) {
        let meta = m.family_meta_ref(f);
        let target = m.family_member_ref(f);
        // Owned: the palette entry keeps the title and target id past the model borrow.
        let title = if meta.title.is_empty() {
            s::untitled().to_string()
        } else {
            meta.title.clone()
        };
        // A room is no row of the list: the palette opened empty leaves it out too, and finds
        // it by its name.
        let room = meta.room.is_some();
        let icon = match room {
            true => IconName::Users,
            false => IconName::ChevronRight,
        };
        entries.push(Entry {
            found_only: room,
            ..entry(icon, title, None, Does::Open(target.to_string()))
        });
    }
    // Each conversation beside those shown, found by its words: the palette opened empty stays
    // short.
    for f in top.iter().chain(&attached) {
        let meta = m.family_meta_ref(f);
        let target = m.family_member_ref(f);
        let title = if meta.title.is_empty() {
            s::untitled()
        } else {
            meta.title.as_str()
        };
        entries.push(Entry {
            found_only: true,
            // Owned: the palette entry keeps its formatted label and target id past the borrow.
            ..entry(
                IconName::Columns,
                s::open_beside_of().replace("{title}", title),
                None,
                Does::OpenBeside(target.to_string()),
            )
        });
    }
    entries
}
