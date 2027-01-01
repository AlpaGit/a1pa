//! What a notice's "Undo" takes back, by kind of action (`notice`), and how a group of one kind
//! is said and shown.

use alpaa_engine::git::Op;
use alpaa_ui::IconName;

use crate::strings as s;

/// What a notice's "Undo" brings back.
pub enum Undoable {
    /// Conversations an import made (`import_open`): undone, they go to the trash.
    Import { ids: Vec<String> },
    /// A fork the user made (`Model::fork`): undone, it goes to the trash, the conversation it
    /// was forked from shown in its place.
    Fork { id: String, from: String },
    /// Conversations put in the trash, the one that was shown, and the panes that showed them
    /// (closed with them, back with them).
    Trash {
        ids: Vec<String>,
        shown: Option<String>,
        panes: Vec<alpaa_engine::panes::Closed>,
    },
    /// A connector removed, and its place in the list. Boxed: a connector's settings (a
    /// server's, an agent's) are far larger than the other undoable actions.
    Connector {
        config: Box<alpaa_engine::config::ConnectorConfig>,
        at: usize,
    },
    /// A wake-up stopped, its conversation and its place. Boxed: larger than most actions.
    Wake {
        id: String,
        at: usize,
        wake: Box<alpaa_engine::wake::Wake>,
    },
    /// A scheduled task removed, and its place in the list. Boxed: larger than most actions.
    Schedule {
        at: usize,
        schedule: Box<alpaa_engine::schedules::Schedule>,
    },
    /// The keys file as it was before the Shortcuts section changed it (None: there was none),
    /// and the action changed (by its name in the file), whose row says why if it cannot go back.
    Keys {
        action: &'static str,
        before: Option<String>,
    },
    /// A preset removed, and its place in the list. Boxed: larger than most actions.
    Preset {
        at: usize,
        preset: Box<alpaa_engine::presets::Preset>,
    },
    /// A permanent model redirect removed, and its place in the list. Boxed: keeps the enum lean.
    Redirect {
        at: usize,
        rule: Box<alpaa_engine::redirect::ModelRedirect>,
    },
    /// A ready-made agent taken back to a1pa's: what the user had changed of it. Boxed: larger
    /// than most actions.
    Ready(Box<alpaa_engine::ready::Changed>),
    /// A model removed from a server, and its place in the server's list.
    ServerModel {
        connector: String,
        settings: alpaa_engine::config::ServerModelSettings,
        at: usize,
    },
    /// A folder untied from a conversation: its folders as they were, the one untied, and the
    /// one that took its place (a folder chosen instead).
    Folder {
        conversation: String,
        before: Vec<std::path::PathBuf>,
        folder: std::path::PathBuf,
        by: Option<std::path::PathBuf>,
    },
    /// A git action that went through (a branch created), and the one that takes it back there.
    Git { folder: std::path::PathBuf, op: Op },
    /// A draft put aside, thrown away: back at its moment.
    Stash { at: i64, text: String },
    /// An edit left with Escape: an edit again.
    Edit(crate::composer::LeftEdit),
    /// A conversation unpinned: pinned again, at the moment it had (its place).
    Unpin { id: String, at: i64 },
    /// A model hidden from the picker: shown again.
    Hide { connector: String, model: String },
    /// A phone removed: let in again.
    Phone(alpaa_engine::phone::RemovedPhone),
    /// A file taken out of a draft: back at its place.
    File {
        conversation: String,
        at: usize,
        file: alpaa_engine::conversations::Attachment,
    },
    /// A side chat cleared (its conversation): what it held, back.
    Side(String),
    /// A conversation snoozed, woken, settled or brought back: its state before.
    Rest {
        id: String,
        snoozed: Option<i64>,
        settled: bool,
    },
    /// A project of the list unpinned, or its icon taken away: what was said of it before.
    Project {
        key: std::path::PathBuf,
        state: alpaa_engine::projects::ProjectState,
    },
    /// A row of the list's foot hidden (`config::ENTRY_PHONE`, `ENTRY_MACHINE`): shown again.
    Entry(&'static str),
    /// A banked reset of this ChatGPT account, spent once the notice goes unused (its time up,
    /// or closed): undone, nothing is spent (AGENTS.md §3.7, `reset`).
    Reset { connector: String },
    /// The trash emptied, what it held at the click deleted for good once the notice goes unused
    /// (its time up, or closed): undone, nothing is deleted (AGENTS.md §3.7).
    EmptyTrash { ids: Vec<String> },
    /// An optimizing work's files put back: the work back in them (`alpaa_engine::optimize`).
    Optimize { conversation: String },
    /// Rules a project kept in one tool only, added to their shared files: taken back out.
    Rules(Vec<alpaa_engine::tool_rules::add::Added>),
    /// An answer written as a rule in a folder's instructions file ("Always"): taken back out.
    /// Boxed: a path and a line, larger than most actions.
    Always(Box<alpaa_engine::questions::always::Rule>),
    /// A gesture on the rooms: each room as it was, a room merged away back. Boxed: a few
    /// rooms' records.
    Room(Box<crate::model::rooms::RoomUndo>),
    /// A pane closed: back where it was (`alpaa_engine::panes`).
    Pane(alpaa_engine::panes::Closed),
    /// Children tidied out of conversation `parent`'s track: back in it.
    Tidied { parent: String, ids: Vec<String> },
    /// Child `id` detached from the track of `from`: back in it.
    Detached { id: String, from: String },
    /// A goal cleared or replaced: back as it was. Boxed: an objective may be long.
    Goal {
        conversation: String,
        goal: Box<alpaa_engine::goal::Goal>,
    },
    /// A review comment taken out of a conversation's draft: back at its place. Boxed: it
    /// carries its passage.
    Comment {
        conversation: String,
        at: usize,
        comment: Box<alpaa_engine::feedback::Comment>,
    },
    /// A change of a work list: the edits that take it back, applied in their order.
    Worklist {
        list: String,
        edits: Vec<alpaa_engine::worklists::Edit>,
    },
}

impl Undoable {
    /// Actions of the same kind in a row are undone together.
    pub(super) fn same_kind(&self, other: &Undoable) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// The line of a group of `n` actions of this kind (n > 1).
    pub(super) fn group_line(&self, n: usize) -> String {
        let text = match self {
            Undoable::Trash { .. } => s::deleted_many(),
            Undoable::Import { .. } => alpaa_engine::import::said::done_many(),
            Undoable::Fork { .. } => alpaa_engine::fork::said::fork_made_many(),
            Undoable::Connector { .. } => s::connectors_removed_many(),
            Undoable::ServerModel { .. } => s::server_models_removed_many(),
            Undoable::Preset { .. } => alpaa_engine::presets::presets_removed_many(),
            Undoable::Redirect { .. } => alpaa_engine::redirect::said::removed_many(),
            Undoable::Ready(_) => alpaa_engine::ready::said::back_done_many(),
            Undoable::Keys { .. } => s::shortcuts_changed_many(),
            Undoable::Schedule { .. } => alpaa_engine::schedules::said::schedules_removed_many(),
            Undoable::Wake { .. } => alpaa_engine::wake::said::wakes_stopped_many(),
            Undoable::Folder { .. } => s::folders_removed_many(),
            Undoable::Git { .. } => s::git_actions_many(),
            Undoable::Stash { .. } => s::stash_dropped_many(),
            Undoable::Edit(_) => s::edit_left_many(),
            Undoable::Unpin { .. } => s::unpinned_many(),
            Undoable::Rest { .. } => s::rested_many(),
            Undoable::Project { .. } => s::projects_changed_many(),
            Undoable::Hide { .. } => s::models_hidden_many(),
            Undoable::Phone(_) => s::phones_removed_many(),
            Undoable::File { .. } => s::files_removed_many(),
            Undoable::Side(_) => alpaa_engine::side::said::side_cleared_many(),
            Undoable::Entry(_) => s::entries_hidden_many(),
            Undoable::Reset { .. } => alpaa_engine::usage::said::use_reset(),
            Undoable::EmptyTrash { .. } => s::trash_emptied_notices(),
            Undoable::Pane(_) => s::panes_closed_many(),
            Undoable::Optimize { .. } => alpaa_engine::optimize::said::optimize_undone_many(),
            Undoable::Always(_) => alpaa_engine::questions::said::decisions_always_many(),
            Undoable::Rules(_) => alpaa_engine::tool_rules::said::added_notices(),
            Undoable::Room(_) => alpaa_engine::rooms::said::room_changed_many(),
            Undoable::Goal { .. } => alpaa_engine::goal::said::goal_changed_many(),
            Undoable::Comment { .. } => s::comments_removed_many(),
            Undoable::Worklist { .. } => alpaa_engine::worklists::said::changed_many(),
            // Actions counted, not the children each one tidied.
            Undoable::Tidied { .. } => return alpaa_engine::subchats::track::grouped(false, n),
            Undoable::Detached { .. } => return alpaa_engine::subchats::track::grouped(true, n),
        };
        text.replace("{n}", &n.to_string())
    }

    /// What the action was about, at a glance.
    pub(super) fn icon(&self) -> IconName {
        match self {
            Undoable::Trash { .. } => IconName::Trash,
            Undoable::Import { .. } => IconName::Download,
            Undoable::Fork { .. } => IconName::GitBranch,
            Undoable::Connector { .. } => IconName::LogOut,
            Undoable::ServerModel { .. } => IconName::Trash,
            Undoable::Preset { .. } => IconName::Trash,
            Undoable::Redirect { .. } => IconName::Trash,
            Undoable::Ready(_) => IconName::Undo,
            Undoable::Keys { .. } => IconName::Key,
            Undoable::Schedule { .. } => IconName::Trash,
            Undoable::Wake { .. } => IconName::Bell,
            Undoable::Folder { .. } => IconName::FolderMinus,
            // A resolution of conflicts by a model is said with its own mark.
            Undoable::Git {
                op: Op::Restore(_), ..
            } => IconName::Sparkles,
            Undoable::Git { .. } => IconName::GitBranch,
            Undoable::Stash { .. } => IconName::Trash,
            Undoable::Edit(_) => IconName::Trash,
            Undoable::Unpin { .. } => IconName::PinOff,
            Undoable::Rest { .. } => IconName::Archive,
            Undoable::Project { .. } => IconName::PinOff,
            Undoable::Goal { .. } => IconName::Flag,
            Undoable::Comment { .. } => IconName::MessageSquare,
            Undoable::Hide { .. } => IconName::EyeOff,
            Undoable::Entry(_) => IconName::EyeOff,
            Undoable::Reset { .. } => IconName::RefreshCw,
            Undoable::EmptyTrash { .. } => IconName::Trash,
            Undoable::Phone(_) => IconName::Smartphone,
            Undoable::File { .. } => IconName::Paperclip,
            Undoable::Side(_) => IconName::Trash,
            Undoable::Pane(_) => IconName::Columns,
            Undoable::Optimize { .. } => IconName::FileText,
            Undoable::Always(_) => IconName::FileText,
            Undoable::Rules(_) => IconName::FileText,
            Undoable::Room(_) => IconName::Users,
            Undoable::Tidied { .. } => IconName::Archive,
            Undoable::Detached { .. } => IconName::LogOut,
            Undoable::Worklist { .. } => IconName::ListPlus,
        }
    }
}
