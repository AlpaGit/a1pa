//! Every action of the app, bound in one keymap (AGENTS.md §7: no shortcut hard-coded in a
//! handler; `secondary` is Cmd on macOS, Ctrl elsewhere).
//!
//! The window's bindings live in the "Workspace" context: a text field below it keeps its own
//! keys (Cmd/Ctrl+Shift+Z redoes its text there, and what Undo took back everywhere else).

use gpui::{App, KeyBinding, actions};

actions!(
    a1pa,
    [
        NewConversation,
        /// The global plus button's project/conversation choice, before anything is created.
        OpenCreateChoice,
        ToggleSidebar,
        ListWider,
        ListNarrower,
        CommandPalette,
        ModelPicker,
        FocusComposer,
        NextConversation,
        PreviousConversation,
        OpenSettings,
        /// The settings opened, never closed (a link to them from a panel beside them).
        ShowSettings,
        /// The Analytics page: what was consumed, day by day over the year.
        OpenAnalytics,
        /// The Analytics page, its conversations ranked by their agents' time in build and tests,
        /// or by their tokens.
        AnalyticsByBuild,
        AnalyticsByTokens,
        /// The Usage page: what each account and key has left.
        OpenUsage,
        /// Optimizes the conversation's instruction files (item 40), the conversation shown
        /// first so the line under its composer says how it goes.
        OptimizeInstructions,
        OpenTrash,
        /// Everything in the trash deleted for good, once the notice's Undo has passed.
        EmptyTrash,
        /// Every settled conversation to the trash at once, with Undo.
        TrashSettledNow,
        /// The processes the agents started, by conversation (`crate::machine`), and those of the
        /// conversation shown stopped.
        OpenMachine,
        EndProcesses,
        /// The user's own keys: `keys.toml` written the first time, then opened.
        EditKeys,
        /// "Connect a phone": the pairing page and its QR code.
        ConnectPhone,
        /// Shows again the rows of the list's foot the user hid ("Hide" on their right click).
        ShowEntries,
        /// Hides the phone's row (or icon) at the foot of the list, as its right click does.
        HidePhoneEntry,
        /// The machine's processors and memory at the foot of the list, shown or hidden.
        ToggleMachineMeter,
        /// The next conversation of the list whose turn ended while the user looked elsewhere.
        NextUnseen,
        /// The conversation shown marked unread: its mark back, until it is opened again.
        MarkUnread,
        /// The track of the conversation shown (`alpaa_engine::subchats::track`): its menu
        /// opened, its finished children tidied, it and its children stopped; the child shown
        /// detached, or the conversation that started it shown.
        ShowTrack,
        ToggleConversationTree,
        OpenSubagentLimits,
        ContinueWithPython,
        ContinueWithUsualTools,
        TidyChildren,
        StopChildren,
        DetachChat,
        OpenParent,
        RenameConversation,
        TrashConversation,
        Undo,
        /// The last group Undo took back, done again (outside a field: a field keeps its own).
        Redo,
        /// The pane closed last, open again where it was, as a browser reopens a tab.
        ReopenPane,
        /// The window over the whole screen, without the system's frame, or back.
        ToggleFullScreen,
        /// The text size, one step up or down among those offered, or back to the default.
        TextLarger,
        TextSmaller,
        TextReset,
        CopyLastReply,
        ToggleGit,
        ToggleBrowser,
        ToggleProgress,
        ToggleBench,
        BrowserWider,
        BrowserNarrower,
        BrowserAddress,
        BrowserReload,
        BrowserZoomIn,
        BrowserZoomOut,
        BrowserZoomReset,
        BrowserPaste,
        BrowserUseYours,
        BrowserUseOwn,
        /// The git panel opened, never closed: where a sync's line under the composer that asks
        /// something of the user takes them, its actions there.
        OpenGit,
        /// The work lists' panel (`worklist_panel`), opened or closed; and, in its items, the
        /// cursor's item moved up or down (`DropItem` drops it).
        ToggleWorklist,
        /// The external project requests panel (`requests_panel`), opened or closed.
        ToggleRequests,
        MoveItemUp,
        MoveItemDown,
        GitPull,
        GitPush,
        CycleTheme,
        Dismiss,
        /// Escape where no field, overlay or menu takes it (a click in the thread, a button
        /// with the focus): what is open closes, else what Escape does in the composer (the
        /// picker, an edit, then the generation, which stops).
        Stop,
        Quit,
        /// A newer version is in place: a1pa quits and starts again on it (`restart`).
        RestartToUpdate,
        /// A look for a newer version now (`alpaa_engine::update`).
        CheckForUpdate,
        /// The window shown again while a1pa works behind it (the Dock's menu on macOS).
        OpenA1pa,
        /// In a list driven from a text field (palette, model picker): the next item, the
        /// previous one, and the highlighted one chosen.
        SelectNextItem,
        SelectPreviousItem,
        ConfirmItem,
        /// In a changed file's lines: the lines picked grow by one, down or up.
        ExtendNextItem,
        ExtendPreviousItem,
        /// The review comments of the conversation shown sent to its agent.
        SendComments,
        /// In a list with a box per row (the conversations to import): the cursor's row ticked,
        /// or no longer. In the model list: the highlighted model gets the next message too.
        ToggleItem,
        /// Spends a banked reset of the ChatGPT account at its limit in the conversation shown
        /// (its countdown first).
        UseReset,
        /// In the Analytics' grid of the year: the cell beside, above or below the cursor.
        CellLeft,
        CellRight,
        CellUp,
        CellDown,
        /// In the `/` commands' list: the highlighted command completed in the field.
        CompleteItem,
        /// In the composer: the message goes now, even during a turn, instead of the queue.
        SendNow,
        /// The thread, a page up or down, from the keyboard.
        PageUp,
        PageDown,
        /// A changed file's lines (the git panel's page): their first or last lines, and a long
        /// line read sideways.
        ScrollToStart,
        ScrollToEnd,
        ScrollLeft,
        ScrollRight,
        /// Pastes into the composer when no field has the focus.
        PasteInComposer,
        /// The N-th conversation of the list.
        OpenConversation1,
        OpenConversation2,
        OpenConversation3,
        OpenConversation4,
        OpenConversation5,
        OpenConversation6,
        OpenConversation7,
        OpenConversation8,
        OpenConversation9,
        /// The conversation shown before, and the one after it again (as a browser does).
        NavigateBack,
        NavigateForward,
        /// The next zone of the window (the list, the thread, the composer, the git panel), and
        /// the one before.
        NextZone,
        PreviousZone,
        /// The menu of what has the focus (a conversation's row): Shift+F10, the Menu key.
        ContextMenu,
        /// Versions, platform, connectors' state and folders, secrets left out, to the clipboard.
        CopyDiagnostic,
        /// What the disk's maintenance did since the start, in the notice.
        CleanupReport,
        /// In the composer: puts the draft aside, or takes one back in an empty field.
        StashDraft,
        /// Takes back a draft put aside (the palette): the only one, else their list.
        TakeBackDraft,
        /// The history over the composer: a message sent, or a text cleared, back into it.
        RecallMessage,
        /// The messages sent in the conversation shown, over the composer: the thread opens on
        /// the one chosen.
        GoToMessage,
        /// In a list driven from a text field: edits the highlighted item (a message sent, a
        /// branch once sent again), or copies it.
        EditItem,
        CopyItem,
        /// The conversation shown, exported as Markdown or JSON (its dialog).
        ExportConversation,
        /// Unfolds the composer's folded paste beside the caret, or every one (the palette).
        UnfoldPastes,
        /// In the open model picker: the first model of the connector after, or before.
        NextConnector,
        PreviousConnector,
        /// Pins the conversation (the list's cursor, else the one shown), or unpins it.
        PinConversation,
        /// In a list driven from a text field: throws away the highlighted item (a draft put
        /// aside), as a browser forgets a suggestion.
        DropItem,
        /// Find in the conversation shown: the bar over the thread, and its steps to the
        /// message found before (older) and after (newer).
        FindInThread,
        FindOlder,
        FindNewer,
        /// The coding agent's mode for the conversation shown (the palette), or back to the
        /// settings' (docs/CONNECTORS.md §6.2).
        ModePlan,
        ModeSupervised,
        ModeEdits,
        ModeAuto,
        ModeFull,
        ModeAsSettings,
        /// Carries out the plan a turn in Plan mode answered, in the mode before Plan.
        RunPlan,
        /// The conversation shown works in a git working copy of its repository
        /// (`alpaa_engine::copies`).
        WorkInCopy,
        PrepareCopy,
        ReviewFlip,
        ReviewAsSettings,
        /// The provider's own web search for the conversation shown, flipped
        /// (`alpaa_engine::web_search`).
        WebSearchFlip,
        /// What is in production for the conversation shown (`alpaa_engine::cutover`): its
        /// project in development or in production, its feature not yet in production or as
        /// its project.
        ProjectDevFlip,
        UnreleasedFlip,
        /// What is left to do in the folder the git panel shows: the panel opened on its TEMP
        /// markers, unfolded.
        ShowUnfinished,
        /// The first of the coding agent's approvals waiting in the conversation shown: allowed
        /// once, allowed for this turn, or denied (docs/CONNECTORS.md §6.3).
        AllowApproval,
        AllowApprovalTurn,
        DenyApproval,
        /// The agent's questions in the conversation shown (`alpaa_engine::questions`): the
        /// first card waiting focused; on a card, its recommended choice taken (the next card
        /// focused then), every recommendation taken at once, and back to the composer. The
        /// Auto mode of the conversation's questions switched, from the palette.
        FocusDecisions,
        TakeRecommended,
        AcceptAllDecisions,
        LeaveDecision,
        AutoAnswersFlip,
        /// The reasoning effort of the model shown: its next level, the lowest after the highest.
        CycleEffort,
        /// The model shown back to its defaults: its default effort, the normal speed.
        ResetModelOptions,
        /// The conversation's recent models: the next one, or the one before.
        NextRecentModel,
        PreviousRecentModel,
        /// The next model of the conversation's connector, or the one before, in the picker's
        /// order, without opening it.
        NextModel,
        PreviousModel,
        /// The speed of the model shown: the next one it runs at, then normal again.
        CycleSpeed,
        /// The reasoning effort of the model shown, one level up or down.
        EffortUp,
        EffortDown,
        /// In a list driven from a text field: stars the highlighted item (a model, first in its
        /// connector's list), or no longer.
        FavoriteItem,
        /// A quick model writes the commit message of the git panel's folder, in its field.
        WriteCommitMessage,
        /// A model resolves the conflicts of the git panel's folder, then the operation goes on;
        /// or it stops doing so (what is resolved stays).
        ResolveConflicts,
        StopResolving,
        /// The sync after each commit turned on or off in the git panel's repository, its last
        /// sync taken back, or the branch it held as rewritten pushed over the remote's.
        ToggleGitSync,
        UndoGitSync,
        PushOverGitSync,
        /// Inspects the main repository from a working copy, or returns to its linked folder.
        SwitchCopyRepository,
        /// The git panel opens on what turns left heavy in its repository, unfolded.
        ShowHeavy,
        /// The git panel's last commit, unusual, taken back (its notice offers to put it back).
        UndoUnusualCommit,
        /// The git panel opens on its pull request's field, where a quick model writes it.
        CreatePullRequest,
        /// A quick model gives the conversation shown a new title.
        RegenerateTitle,
        /// A side question beside the conversation shown, in its dialog (`side_chat`).
        OpenSideChat,
        /// A new conversation that carries on from the one shown, opened by a brief of its key
        /// points (`fresh`).
        StartFresh,
        /// A fork of the conversation shown, as it stands, opened (`alpaa_engine::fork`).
        ForkConversation,
        // The conversation's goal (`alpaa_engine::goal`): set, opened, paused, resumed, cleared.
        SetGoal,
        ShowGoal,
        PauseGoal,
        ResumeGoal,
        ClearGoal,
        /// Files joined to the draft, from the system's file picker.
        AttachFiles,
        /// The composer's microphone: listens, or writes what was said (`dictation`); and the
        /// settings on dictation's section.
        Dictate,
        DictationSettings,
        /// What is selected in the editor open beside a1pa, joined to the draft
        /// (`alpaa_engine::editor`).
        AttachEditor,
        /// The composer's "+" menu, the coding agent's mode menu, the folder chip's menu, each
        /// opened from the keyboard; another conversation's context, from its picker.
        OpenAddMenu,
        OpenModeMenu,
        OpenAgentMenu,
        OpenFolderMenu,
        AttachContext,
        /// On the goal's line (it has the focus): opened in place, or closed.
        ToggleGoal,
        /// On a file joined to the draft (its chip has the focus): opened whole, taken out,
        /// moved before the one before it or after the one after it.
        OpenFile,
        RemoveFile,
        MoveFileLeft,
        MoveFileRight,
        /// In an image opened whole: the message's image before it, or after it.
        PreviousImage,
        NextImage,
        /// From the palette: the reply being written stops, whatever else is open (Escape
        /// closes what is open first).
        StopReply,
        /// From the palette: the last action offered in the notice is undone.
        UndoLast,
        /// From the palette: what Undo took back last is done again (Redo, without its key's
        /// once per press).
        RedoLast,
        /// From the palette: the conversation's end, as "Jump to bottom".
        JumpToBottom,
        /// The thread brought to the user's request above what is read, or to the next one.
        PreviousRequest,
        NextRequest,
        /// From the palette: the last message sent back in the composer, to edit it (a branch).
        EditLastMessage,
        /// From the palette: a new answer to the last reply's question (a branch).
        RegenerateLastReply,
        /// From the palette: the first message in the queue back in the composer, or sent now.
        EditQueued,
        SendQueuedNow,
        /// In the conversation list: the cursor's project opens, or closes (or the cursor goes up
        /// to the project of its conversation).
        ExpandItem,
        CollapseItem,
        /// From the palette: the message under the thread's cursor (else the newest) copied.
        CopyMessage,
        /// From the palette: that message's version before it, or after it (another branch).
        PreviousVersion,
        NextVersion,
        /// Lists the versions of the whole conversation shown.
        ShowBranches,
        /// Moves the highlighted branch of the branch picker to the trash.
        TrashBranch,
        /// The panes side by side: the active one closes (never the last), the N-th one is where
        /// the user types, and the list's cursor opens beside those shown.
        ClosePane,
        FocusPane1,
        FocusPane2,
        FocusPane3,
        FocusPane4,
        OpenBeside,
        /// From the palette: the panes evened, and the one alone on its row (three panes) sent
        /// to the other row.
        EvenPanes,
        FlipPanes,
    ]
);

/// The next conversation whose turn ended unseen (`NextUnseen`).
pub const NEXT_UNSEEN_KEYS: &str = "secondary-shift-l";
/// The keys that answer the first approval waiting, from anywhere in the window: its card shows
/// them.
pub const ALLOW_KEYS: &str = "secondary-y";
pub const ALLOW_TURN_KEYS: &str = "secondary-shift-y";
pub const DENY_KEYS: &str = "secondary-shift-n";
/// The first of the agent's questions waiting in the conversation shown, focused: Enter then
/// takes its recommended choice.
pub const DECISIONS_KEYS: &str = "secondary-shift-r";
/// The history of the messages sent and the texts cleared, over the composer.
pub const RECALL_KEYS: &str = "secondary-r";
/// The messages sent in the conversation shown, to go to one.
pub const GOTO_KEYS: &str = "secondary-g";
/// Files joined to the draft from the file picker; its button shows it.
pub const ATTACH_KEYS: &str = "secondary-u";
/// The editor's selection joined to the draft (the palette shows it).
pub const EDITOR_KEYS: &str = "secondary-e";
/// The text selected in a reply, quoted in the message being written: Alt+Q, except on macOS,
/// where Option+Q types a character (Ctrl is free there: Cmd is the shortcuts' key).
#[cfg(not(target_os = "macos"))]
pub const QUOTE_KEYS: &str = "alt-q";
#[cfg(target_os = "macos")]
pub const QUOTE_KEYS: &str = "ctrl-q";
/// The active pane closes; the last one closed opens again, as a browser's tab.
pub const CLOSE_PANE_KEYS: &str = "secondary-w";
pub const REOPEN_PANE_KEYS: &str = "secondary-shift-t";
/// What Undo took back, done again: Cmd/Ctrl+Shift+Z everywhere, Ctrl+Y too where Windows and
/// Linux use it (Cmd+Y is no redo on macOS).
pub const REDO_KEYS: &str = "secondary-shift-z";
#[cfg(not(target_os = "macos"))]
const REDO_KEYS_Y: &str = "ctrl-y";
/// The whole screen: F11, as browsers and Windows apps do; Ctrl+Cmd+F on macOS, its own key.
#[cfg(not(target_os = "macos"))]
pub const FULL_SCREEN_KEYS: &str = "f11";
#[cfg(target_os = "macos")]
pub const FULL_SCREEN_KEYS: &str = "ctrl-cmd-f";
/// The text a step larger (the plus key, shifted or not, on the digit row or the keypad), and
/// back to its default size (the zero, under its French keyboard's name too). No key makes it
/// smaller: Cmd/Ctrl and the minus key open conversation 6 on a French keyboard; the wheel with
/// Cmd/Ctrl held and the palette do.
pub const TEXT_LARGER_KEYS: &str = "secondary-=";
const TEXT_LARGER_KEYS_PLUS: &str = "secondary-+";
pub const TEXT_RESET_KEYS: &str = "secondary-0";
const TEXT_RESET_KEYS_AZERTY: &str = "secondary-à";
/// The next match of the find bar (what Enter does in it), and the one before.
pub const FIND_AGAIN_KEYS: &str = "f3";
pub const FIND_BACK_KEYS: &str = "shift-f3";
/// An entry moved to the trash, as each system's file manager does it (Cmd+Backspace on macOS,
/// whose laptops have no forward Delete key).
#[cfg(not(target_os = "macos"))]
const TRASH_KEYS: &str = "delete";
#[cfg(target_os = "macos")]
const TRASH_KEYS: &str = "cmd-backspace";
#[cfg(not(target_os = "macos"))]
pub const TRASH_BRANCH_KEYS: &str = "secondary-shift-delete";
#[cfg(target_os = "macos")]
pub const TRASH_BRANCH_KEYS: &str = "secondary-alt-backspace";
/// The N-th pane: Alt and its digit, since Cmd/Ctrl and a digit open the N-th conversation of
/// the list; Ctrl on macOS, where Option and a digit type a character. And the same on a French
/// keyboard's digit row.
#[cfg(not(target_os = "macos"))]
pub const PANE_KEYS: [&str; 4] = ["alt-1", "alt-2", "alt-3", "alt-4"];
#[cfg(target_os = "macos")]
pub const PANE_KEYS: [&str; 4] = ["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4"];
#[cfg(not(target_os = "macos"))]
const PANE_KEYS_AZERTY: [&str; 4] = ["alt-&", "alt-é", "alt-\"", "alt-'"];
#[cfg(target_os = "macos")]
const PANE_KEYS_AZERTY: [&str; 4] = ["ctrl-&", "ctrl-é", "ctrl-\"", "ctrl-'"];

pub fn bind(cx: &mut App) {
    cx.bind_keys(keymap());
}

/// The whole keymap.
pub fn keymap() -> Vec<KeyBinding> {
    let w = Some("Workspace");
    let mut keys = vec![
        KeyBinding::new("secondary-n", NewConversation, w),
        KeyBinding::new("secondary-b", ToggleSidebar, w),
        KeyBinding::new("secondary-k", CommandPalette, w),
        KeyBinding::new(crate::composer::MODEL_KEYS, ModelPicker, w),
        KeyBinding::new("secondary-l", FocusComposer, w),
        KeyBinding::new("ctrl-tab", NextConversation, w),
        KeyBinding::new("ctrl-shift-tab", PreviousConversation, w),
        KeyBinding::new("secondary-,", OpenSettings, w),
        KeyBinding::new("secondary-shift-u", OpenUsage, w),
        KeyBinding::new("f2", RenameConversation, w),
        KeyBinding::new("secondary-shift-backspace", TrashConversation, w),
        // Right after an undoable action, until the user types: even in a field, whose own undo
        // is bound at the same depth, before. First: its main key, as the Shortcuts list and the
        // hints show it.
        KeyBinding::new("secondary-z", Undo, Some("Undoable")),
        KeyBinding::new("secondary-z", Undo, Some("Undoable > TextArea")),
        // Outside a field: a field below binds its own redo deeper. Before the approval's Ctrl+Y
        // (bound at the same depth): while an approval waits, Ctrl+Y answers it.
        KeyBinding::new(REDO_KEYS, Redo, w),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new(REDO_KEYS_Y, Redo, w),
        KeyBinding::new(FULL_SCREEN_KEYS, ToggleFullScreen, w),
        KeyBinding::new(TEXT_LARGER_KEYS, TextLarger, w),
        KeyBinding::new(TEXT_LARGER_KEYS_PLUS, TextLarger, w),
        KeyBinding::new(TEXT_RESET_KEYS, TextReset, w),
        KeyBinding::new(TEXT_RESET_KEYS_AZERTY, TextReset, w),
        // The find bar's steps from anywhere (from its field, its own keys run first): open, or
        // opened on the words searched last.
        KeyBinding::new(FIND_AGAIN_KEYS, FindOlder, w),
        KeyBinding::new(FIND_BACK_KEYS, FindNewer, w),
        KeyBinding::new("secondary-shift-c", CopyLastReply, w),
        KeyBinding::new("secondary-shift-g", ToggleGit, w),
        KeyBinding::new(crate::progress_panel::TOGGLE_KEYS, ToggleProgress, w),
        KeyBinding::new("down", SelectNextItem, Some("ProgressGallery")),
        KeyBinding::new("up", SelectPreviousItem, Some("ProgressGallery")),
        KeyBinding::new("enter", ConfirmItem, Some("ProgressGallery")),
        KeyBinding::new("escape", Dismiss, Some("ProgressZoom")),
        KeyBinding::new("left", PreviousImage, Some("ProgressZoom")),
        KeyBinding::new("right", NextImage, Some("ProgressZoom")),
        KeyBinding::new("up", PreviousImage, Some("ProgressZoom")),
        KeyBinding::new("down", NextImage, Some("ProgressZoom")),
        KeyBinding::new(crate::browser_panel::TOGGLE_KEYS, ToggleBrowser, w),
        KeyBinding::new(crate::bench_panel::TOGGLE_KEYS, ToggleBench, w),
        KeyBinding::new("secondary-alt-right", BrowserWider, w),
        KeyBinding::new("secondary-alt-left", BrowserNarrower, w),
        KeyBinding::new("secondary-l", BrowserAddress, Some("BrowserPanel")),
        KeyBinding::new("secondary-r", BrowserReload, Some("BrowserPanel")),
        // The panel keeps its own zoom keys, deeper than the text size's, the same ones.
        KeyBinding::new("secondary-=", BrowserZoomIn, Some("BrowserPanel")),
        KeyBinding::new(TEXT_LARGER_KEYS_PLUS, BrowserZoomIn, Some("BrowserPanel")),
        KeyBinding::new("secondary--", BrowserZoomOut, Some("BrowserPanel")),
        KeyBinding::new("secondary-0", BrowserZoomReset, Some("BrowserPanel")),
        KeyBinding::new(
            TEXT_RESET_KEYS_AZERTY,
            BrowserZoomReset,
            Some("BrowserPanel"),
        ),
        KeyBinding::new("secondary-v", BrowserPaste, Some("BrowserPage")),
        KeyBinding::new(crate::worklist_panel::TOGGLE_KEYS, ToggleWorklist, w),
        KeyBinding::new(crate::requests_panel::TOGGLE_KEYS, ToggleRequests, w),
        KeyBinding::new("secondary-shift-j", OpenSideChat, w),
        KeyBinding::new(NEXT_UNSEEN_KEYS, NextUnseen, w),
        KeyBinding::new(REOPEN_PANE_KEYS, ReopenPane, w),
        KeyBinding::new("escape", Dismiss, Some("Overlay")),
        KeyBinding::new("escape", Dismiss, Some("ThreadTimeline")),
        KeyBinding::new("down", SelectNextItem, Some("CreateChoice")),
        KeyBinding::new("tab", SelectNextItem, Some("CreateChoice")),
        KeyBinding::new("up", SelectPreviousItem, Some("CreateChoice")),
        KeyBinding::new("shift-tab", SelectPreviousItem, Some("CreateChoice")),
        KeyBinding::new("enter", ConfirmItem, Some("CreateChoice")),
        KeyBinding::new("space", ConfirmItem, Some("CreateChoice")),
        // The fields, overlays and menus below bind Escape deeper: this one only acts where
        // none of them has the focus.
        KeyBinding::new("escape", Stop, w),
        KeyBinding::new("secondary-q", Quit, w),
        // Bound after the text field's own keys, at the same depth: these win in their lists.
        KeyBinding::new("down", SelectNextItem, Some("Palette > TextArea")),
        KeyBinding::new("up", SelectPreviousItem, Some("Palette > TextArea")),
        KeyBinding::new("down", SelectNextItem, Some("Picking > TextArea")),
        KeyBinding::new("up", SelectPreviousItem, Some("Picking > TextArea")),
        // A page of their list, and its ends (the field keeps Home and End for its caret: one
        // line, where Cmd/Ctrl+Home and End would only do the same).
        KeyBinding::new("pageup", PageUp, Some("Palette > TextArea")),
        KeyBinding::new("pagedown", PageDown, Some("Palette > TextArea")),
        KeyBinding::new("secondary-home", ScrollToStart, Some("Palette > TextArea")),
        KeyBinding::new("secondary-end", ScrollToEnd, Some("Palette > TextArea")),
        KeyBinding::new("pageup", PageUp, Some("Picking > TextArea")),
        KeyBinding::new("pagedown", PageDown, Some("Picking > TextArea")),
        KeyBinding::new("secondary-home", ScrollToStart, Some("Picking > TextArea")),
        KeyBinding::new("secondary-end", ScrollToEnd, Some("Picking > TextArea")),
        KeyBinding::new("enter", ConfirmItem, Some("Picking > TextArea")),
        // In the history's filter: its arrows and Enter drive its list.
        KeyBinding::new("down", SelectNextItem, Some("Recalling > TextArea")),
        KeyBinding::new("up", SelectPreviousItem, Some("Recalling > TextArea")),
        KeyBinding::new("enter", ConfirmItem, Some("Recalling > TextArea")),
        // In the filter of the messages to go to: its arrows and Enter drive its list; its keys
        // copy and edit the message highlighted (a selection in the filter copies first).
        KeyBinding::new("down", SelectNextItem, Some("GoingTo > TextArea")),
        KeyBinding::new("up", SelectPreviousItem, Some("GoingTo > TextArea")),
        KeyBinding::new("enter", ConfirmItem, Some("GoingTo > TextArea")),
        KeyBinding::new(crate::composer::GOTO_COPY_KEYS, CopyItem, Some("GoingTo")),
        KeyBinding::new(crate::composer::GOTO_EDIT_KEYS, EditItem, Some("GoingTo")),
        // The highlighted model gets the next message too, or no longer (Shift and a click).
        KeyBinding::new("shift-enter", ToggleItem, Some("Picking > TextArea")),
        KeyBinding::new(
            "secondary-shift-down",
            NextConnector,
            Some("Picking > TextArea"),
        ),
        KeyBinding::new(
            "secondary-shift-up",
            PreviousConnector,
            Some("Picking > TextArea"),
        ),
        // The conversation list, once it has the focus (Tab, F6): its cursor, its row's actions.
        KeyBinding::new("down", SelectNextItem, Some("SideList")),
        KeyBinding::new("up", SelectPreviousItem, Some("SideList")),
        KeyBinding::new("enter", ConfirmItem, Some("SideList")),
        KeyBinding::new("right", ExpandItem, Some("SideList")),
        KeyBinding::new("left", CollapseItem, Some("SideList")),
        // Its first row and its last (Page Up and Down, the window's, page it where it has them).
        KeyBinding::new("home", ScrollToStart, Some("SideList")),
        KeyBinding::new("end", ScrollToEnd, Some("SideList")),
        KeyBinding::new("delete", TrashConversation, Some("SideList")),
        KeyBinding::new("shift-f10", ContextMenu, Some("SideList")),
        KeyBinding::new("menu", ContextMenu, Some("SideList")),
        KeyBinding::new(
            TRASH_BRANCH_KEYS,
            TrashBranch,
            Some("BranchPicker > TextArea"),
        ),
        KeyBinding::new("shift-f10", ContextMenu, Some("SideAnswer")),
        KeyBinding::new("menu", ContextMenu, Some("SideAnswer")),
        // The track of a conversation's children, from its line.
        KeyBinding::new("shift-f10", ContextMenu, Some("Track")),
        KeyBinding::new("menu", ContextMenu, Some("Track")),
        KeyBinding::new("secondary-enter", OpenBeside, Some("SideList")),
        // The conversations to import: from their filter, the arrows go to the rows and Enter
        // imports; once the rows have the focus, the cursor, its box, the import.
        KeyBinding::new("down", SelectNextItem, Some("ImportFilter > TextArea")),
        KeyBinding::new("up", SelectPreviousItem, Some("ImportFilter > TextArea")),
        KeyBinding::new("enter", ConfirmItem, Some("ImportFilter > TextArea")),
        KeyBinding::new("down", SelectNextItem, Some("ImportList")),
        KeyBinding::new("up", SelectPreviousItem, Some("ImportList")),
        KeyBinding::new("enter", ConfirmItem, Some("ImportList")),
        KeyBinding::new("space", ToggleItem, Some("ImportList")),
        // The settings' index, once it has the focus (F6): its cursor, a section brought up.
        KeyBinding::new("down", SelectNextItem, Some("SettingsIndex")),
        KeyBinding::new("up", SelectPreviousItem, Some("SettingsIndex")),
        KeyBinding::new("enter", ConfirmItem, Some("SettingsIndex")),
        KeyBinding::new("home", ScrollToStart, Some("SettingsIndex")),
        KeyBinding::new("end", ScrollToEnd, Some("SettingsIndex")),
        KeyBinding::new("left", CellLeft, Some("AnalyticsGrid")),
        KeyBinding::new("right", CellRight, Some("AnalyticsGrid")),
        KeyBinding::new("up", CellUp, Some("AnalyticsGrid")),
        KeyBinding::new("down", CellDown, Some("AnalyticsGrid")),
        KeyBinding::new("enter", ConfirmItem, Some("AnalyticsGrid")),
        KeyBinding::new("space", ConfirmItem, Some("AnalyticsGrid")),
        KeyBinding::new("enter", ConfirmItem, Some("AnalyticsRank")),
        // The git panel's changed files, once their list has the focus (Tab): its cursor, a
        // file opened, its menu.
        // What is left to do in the git panel's folder: its rows and head, a row's place copied.
        KeyBinding::new("down", SelectNextItem, Some("GitUnfinished")),
        KeyBinding::new("up", SelectPreviousItem, Some("GitUnfinished")),
        KeyBinding::new("enter", ConfirmItem, Some("GitUnfinished")),
        KeyBinding::new("secondary-c", CopyItem, Some("GitUnfinished")),
        KeyBinding::new("down", SelectNextItem, Some("GitHeavy")),
        KeyBinding::new("up", SelectPreviousItem, Some("GitHeavy")),
        KeyBinding::new("enter", ConfirmItem, Some("GitHeavy")),
        KeyBinding::new(TRASH_KEYS, DropItem, Some("GitHeavy")),
        KeyBinding::new("down", SelectNextItem, Some("GitChanges")),
        KeyBinding::new("up", SelectPreviousItem, Some("GitChanges")),
        KeyBinding::new("enter", ConfirmItem, Some("GitChanges")),
        KeyBinding::new("shift-f10", ContextMenu, Some("GitChanges")),
        KeyBinding::new("menu", ContextMenu, Some("GitChanges")),
        // A work list's items, once their list has the focus (Tab): its cursor, an item unfolded,
        // its menu, moved, dropped.
        KeyBinding::new("down", SelectNextItem, Some("WorklistItems")),
        KeyBinding::new("up", SelectPreviousItem, Some("WorklistItems")),
        KeyBinding::new("enter", ConfirmItem, Some("WorklistItems")),
        KeyBinding::new("shift-f10", ContextMenu, Some("WorklistItems")),
        KeyBinding::new("menu", ContextMenu, Some("WorklistItems")),
        KeyBinding::new("alt-up", MoveItemUp, Some("WorklistItems")),
        KeyBinding::new("alt-down", MoveItemDown, Some("WorklistItems")),
        KeyBinding::new("delete", DropItem, Some("WorklistItems")),
        // A changed file's lines, once their page has the focus (a click, F6): a line up or down,
        // sideways, either end.
        KeyBinding::new("down", SelectNextItem, Some("DiffView")),
        KeyBinding::new("up", SelectPreviousItem, Some("DiffView")),
        KeyBinding::new("shift-down", ExtendNextItem, Some("DiffView")),
        KeyBinding::new("shift-up", ExtendPreviousItem, Some("DiffView")),
        KeyBinding::new("enter", ConfirmItem, Some("DiffView")),
        KeyBinding::new("left", ScrollLeft, Some("DiffView")),
        KeyBinding::new("right", ScrollRight, Some("DiffView")),
        KeyBinding::new("home", ScrollToStart, Some("DiffView")),
        KeyBinding::new("end", ScrollToEnd, Some("DiffView")),
        // The thread, once it has the focus (F6): a cursor on its messages, a message's menu.
        KeyBinding::new("down", SelectNextItem, Some("ThreadZone")),
        KeyBinding::new("up", SelectPreviousItem, Some("ThreadZone")),
        KeyBinding::new("shift-f10", ContextMenu, Some("ThreadZone")),
        KeyBinding::new("enter", ConfirmItem, Some("ThreadZone")),
        KeyBinding::new("right", ExpandItem, Some("ThreadZone")),
        KeyBinding::new("left", CollapseItem, Some("ThreadZone")),
        KeyBinding::new("menu", ContextMenu, Some("ThreadZone")),
        // Its first message (a window loaded around it) and its end.
        KeyBinding::new("home", ScrollToStart, Some("ThreadZone")),
        KeyBinding::new("end", ScrollToEnd, Some("ThreadZone")),
        KeyBinding::new("secondary-home", ScrollToStart, Some("ThreadZone")),
        KeyBinding::new("secondary-end", ScrollToEnd, Some("ThreadZone")),
        // The `/` commands' list above the composer, while a command's word is typed.
        KeyBinding::new("down", SelectNextItem, Some("Slashing > TextArea")),
        KeyBinding::new("up", SelectPreviousItem, Some("Slashing > TextArea")),
        KeyBinding::new("enter", ConfirmItem, Some("Slashing > TextArea")),
        KeyBinding::new("tab", CompleteItem, Some("Slashing > TextArea")),
        KeyBinding::new("secondary-enter", SendNow, Some("Composer > TextArea")),
        KeyBinding::new("secondary-s", StashDraft, Some("Composer > TextArea")),
        KeyBinding::new("shift-delete", DropItem, Some("Stashing > TextArea")),
        // In the open model picker: the highlighted model starred, or hidden.
        KeyBinding::new("secondary-d", FavoriteItem, Some("Picking > TextArea")),
        KeyBinding::new("shift-delete", DropItem, Some("Picking > TextArea")),
        KeyBinding::new("secondary-f", FindInThread, w),
        KeyBinding::new(RECALL_KEYS, RecallMessage, w),
        KeyBinding::new(GOTO_KEYS, GoToMessage, w),
        KeyBinding::new("secondary-shift-p", PinConversation, w),
        KeyBinding::new(crate::composer::EFFORT_KEYS, CycleEffort, w),
        KeyBinding::new(crate::composer::NEXT_MODEL_KEYS, NextRecentModel, w),
        KeyBinding::new(crate::composer::PREVIOUS_MODEL_KEYS, PreviousRecentModel, w),
        KeyBinding::new(crate::composer::STEP_MODEL_KEYS, NextModel, w),
        KeyBinding::new(crate::composer::STEP_MODEL_KEYS_AZERTY, NextModel, w),
        KeyBinding::new(crate::composer::STEP_BACK_MODEL_KEYS, PreviousModel, w),
        KeyBinding::new(crate::composer::SPEED_KEYS, CycleSpeed, w),
        // On the model's panel: Left and Right step the effort (Enter opens the list, Escape
        // closes it: a menu's keys).
        KeyBinding::new("right", EffortUp, Some("ModelPanel")),
        KeyBinding::new("left", EffortDown, Some("ModelPanel")),
        KeyBinding::new("delete", ResetModelOptions, Some("ModelPanel")),
        KeyBinding::new(crate::git_panel::WRITE_MESSAGE_KEYS, WriteCommitMessage, w),
        KeyBinding::new("shift-enter", FindNewer, Some("ThreadFind > TextArea")),
        KeyBinding::new("up", FindOlder, Some("ThreadFind > TextArea")),
        KeyBinding::new("down", FindNewer, Some("ThreadFind > TextArea")),
        KeyBinding::new("pageup", PageUp, w),
        KeyBinding::new("pagedown", PageDown, w),
        KeyBinding::new(crate::thread::REQUEST_UP_KEYS, PreviousRequest, w),
        KeyBinding::new(crate::thread::REQUEST_DOWN_KEYS, NextRequest, w),
        // A field below has its own paste, deeper: this one only acts where none has the focus.
        KeyBinding::new("secondary-v", PasteInComposer, w),
        KeyBinding::new(ATTACH_KEYS, AttachFiles, w),
        KeyBinding::new(EDITOR_KEYS, AttachEditor, w),
        KeyBinding::new(crate::composer::DICTATE_KEYS, Dictate, w),
        KeyBinding::new(crate::composer::PLUS_KEYS, OpenAddMenu, w),
        KeyBinding::new(crate::composer::MODE_KEYS, OpenModeMenu, w),
        KeyBinding::new(crate::composer::FOLDER_KEYS, OpenFolderMenu, w),
        // Text selected in a reply: copied where no field takes the keys first (a field binds its
        // own copy deeper), quoted in the composer.
        KeyBinding::new("secondary-c", alpaa_ui::markdown::CopySelection, w),
        KeyBinding::new(QUOTE_KEYS, alpaa_ui::markdown::QuoteSelection, w),
        // A file's chip, once it has the focus (Tab from the field): deeper than the window's
        // Alt+arrows, which go back and forth between conversations elsewhere.
        KeyBinding::new("enter", OpenFile, Some("FileChip")),
        KeyBinding::new("space", OpenFile, Some("FileChip")),
        KeyBinding::new("delete", RemoveFile, Some("FileChip")),
        KeyBinding::new("backspace", RemoveFile, Some("FileChip")),
        KeyBinding::new("alt-left", MoveFileLeft, Some("FileChip")),
        KeyBinding::new("alt-right", MoveFileRight, Some("FileChip")),
        // The goal's line, focused by Tab: opened in place, or closed.
        KeyBinding::new("enter", ToggleGoal, Some("GoalLine")),
        KeyBinding::new("space", ToggleGoal, Some("GoalLine")),
        KeyBinding::new("left", PreviousImage, Some("Preview")),
        KeyBinding::new("right", NextImage, Some("Preview")),
        KeyBinding::new(CLOSE_PANE_KEYS, ClosePane, w),
        KeyBinding::new("f6", NextZone, w),
        KeyBinding::new("shift-f6", PreviousZone, w),
        KeyBinding::new("alt-left", NavigateBack, w),
        KeyBinding::new("alt-right", NavigateForward, w),
        // The keyboard's own Back and Forward keys; the mouse's side buttons go the same way
        // (`workspace::gestures`).
        KeyBinding::new("back", NavigateBack, w),
        KeyBinding::new("forward", NavigateForward, w),
        // While an approval waits in the conversation shown ("Asking"): from anywhere, the
        // composer's field too, whose own Ctrl+Y redoes, at the same depth, before.
        KeyBinding::new(ALLOW_KEYS, AllowApproval, Some("Asking")),
        KeyBinding::new(
            ALLOW_KEYS,
            AllowApproval,
            Some("Asking > Composer > TextArea"),
        ),
        KeyBinding::new(ALLOW_TURN_KEYS, AllowApprovalTurn, Some("Asking")),
        KeyBinding::new(DENY_KEYS, DenyApproval, Some("Asking")),
        KeyBinding::new(DECISIONS_KEYS, FocusDecisions, w),
        // A question's card, focused by Tab or by its keys.
        KeyBinding::new("enter", TakeRecommended, Some("Decision")),
        KeyBinding::new("secondary-enter", AcceptAllDecisions, Some("Decision")),
        // The export's dialog: its main action, Save.
        KeyBinding::new("secondary-enter", ConfirmItem, Some("Export")),
        KeyBinding::new("enter", ConfirmItem, Some("Export")),
        KeyBinding::new("escape", LeaveDecision, Some("Decision")),
    ];
    keys.extend([
        KeyBinding::new("secondary-1", OpenConversation1, w),
        KeyBinding::new("secondary-2", OpenConversation2, w),
        KeyBinding::new("secondary-3", OpenConversation3, w),
        KeyBinding::new("secondary-4", OpenConversation4, w),
        KeyBinding::new("secondary-5", OpenConversation5, w),
        KeyBinding::new("secondary-6", OpenConversation6, w),
        KeyBinding::new("secondary-7", OpenConversation7, w),
        KeyBinding::new("secondary-8", OpenConversation8, w),
        KeyBinding::new("secondary-9", OpenConversation9, w),
        // The same keys on a French (AZERTY) keyboard, whose digit row types these unshifted.
        KeyBinding::new("secondary-&", OpenConversation1, w),
        KeyBinding::new("secondary-é", OpenConversation2, w),
        KeyBinding::new("secondary-\"", OpenConversation3, w),
        KeyBinding::new("secondary-'", OpenConversation4, w),
        KeyBinding::new("secondary-(", OpenConversation5, w),
        KeyBinding::new("secondary--", OpenConversation6, w),
        KeyBinding::new("secondary-è", OpenConversation7, w),
        KeyBinding::new("secondary-_", OpenConversation8, w),
        KeyBinding::new("secondary-ç", OpenConversation9, w),
    ]);
    // The panes by their number, the digit row of a French keyboard too.
    keys.extend([
        KeyBinding::new(PANE_KEYS[0], FocusPane1, w),
        KeyBinding::new(PANE_KEYS[1], FocusPane2, w),
        KeyBinding::new(PANE_KEYS[2], FocusPane3, w),
        KeyBinding::new(PANE_KEYS[3], FocusPane4, w),
        KeyBinding::new(PANE_KEYS_AZERTY[0], FocusPane1, w),
        KeyBinding::new(PANE_KEYS_AZERTY[1], FocusPane2, w),
        KeyBinding::new(PANE_KEYS_AZERTY[2], FocusPane3, w),
        KeyBinding::new(PANE_KEYS_AZERTY[3], FocusPane4, w),
    ]);
    keys
}

pub(crate) mod listed;

#[cfg(test)]
mod tests;
