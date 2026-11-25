//! The git panel beside the conversation: the repositories of its folders, one shown at a time,
//! each with the one action it needs next and the quick actions (pull, commit, push, switch
//! branch) at hand. Closed by default; the title bar keeps a quiet summary (AGENTS.md §3: at
//! rest, only the list, the conversation and the composer).

mod branches;
mod commit;
mod diff;
mod file_keys;
mod file_menu;
mod folders;
mod foot;
mod heavy;
mod heavy_keys;
mod message;
mod pr;
mod repo;
mod resolve;
mod rows;
mod scripts;
mod synced;
mod unfinished;
mod view;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use alpaa_engine::git::{GitError, Head, Op};
use alpaa_ui::{Menu, MenuDismissed, MenuEntry, TextArea, TextAreaEvent, TextSize, size, space};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, ScrollHandle, Subscription, Task,
    Window,
};

use crate::model::{Change, Model};
use crate::strings as s;
use commit::sent_unchanged;

pub use diff::{DiffEvent, DiffView};
pub use message::WRITE_MESSAGE_KEYS;
pub use rows::{counts, counts_row, folder_name};

/// While the panel is open and the window active: a look every so often, and a fetch less often
/// (it goes to the remote). Every folder of the conversation is kept fresh this way.
const LOOK_EVERY: Duration = Duration::from_secs(10);
const FETCH_EVERY: u32 = 30;
/// A click on a menu's own trigger closes it first (outside the menu): it must not reopen it.
/// Nor must the Enter that picked in a menu or the branch picker: the focus is back on the
/// trigger when the key comes up, which presses it.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

pub enum GitPanelEvent {
    Close,
    /// An action in a folder's repository went through and can be taken back (a branch just
    /// created): the window's notice says `text` and offers to run `undo` there.
    Undoable {
        text: String,
        folder: PathBuf,
        undo: Op,
    },
    /// An action taken back from the panel itself (the Undo of a resolution's outcome): the
    /// window's notice no longer offers it.
    Undone(Op),
    /// The Undo of a resolution was refused while the panel is closed (from the window's
    /// notice): the window says why, in `text`.
    Refused {
        text: String,
        folder: PathBuf,
    },
    /// A changed file's lines, asked (a click on its row, Enter on its cursor, the arrows while
    /// they show): `path` of the repository of `folder`, the conversation's folder shown; against
    /// the commit `against` for a file a model resolved.
    Diff {
        folder: PathBuf,
        path: String,
        against: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuKind {
    /// The conversation's folders: show another, add one, remove this one.
    Folders,
    /// The actions beside the main one.
    Actions,
}

struct OpenMenu {
    kind: MenuKind,
    menu: Entity<Menu>,
    /// Where the focus was: it goes back there when the menu closes.
    restore: Option<FocusHandle>,
    _dismissed: Subscription,
}

pub struct GitPanel {
    model: Entity<Model>,
    open: bool,
    /// The window is in front: in the background, the panel does not look.
    active: bool,
    /// The folders last looked at: one that joins (another conversation, an added folder) is
    /// looked at on arrival.
    seen: Vec<PathBuf>,
    /// The folder shown, whose commit message is in the field.
    shown: Option<PathBuf>,
    /// A conversation is shown (with no folder, the panel offers to choose one).
    has_conversation: bool,
    message: Entity<TextArea>,
    /// The new pull request's field (`pr`), whether it is open, what a model last put in it, and
    /// whether Create was pressed (it closes once the pull request is made).
    pr_field: Entity<TextArea>,
    pr_open: bool,
    pr_written: Option<String>,
    pr_sent: bool,
    /// Commit messages begun in the other folders: back when their folder is shown again.
    messages: HashMap<PathBuf, String>,
    /// What each folder's pull request field held when it closed, back when it opens again.
    pr_texts: HashMap<PathBuf, String>,
    /// A commit was asked in this folder with this message, as typed: it stays until the commit
    /// went through, and then only that message goes (one typed meanwhile stays).
    committing: Option<(PathBuf, String)>,
    /// The folder whose commit message a model writes into the field (`message`).
    streaming: Option<PathBuf>,
    /// The message a model last put in the field, as it came: another one may replace it.
    written: Option<String>,
    /// When the user stopped the message last: the button in its corner turns back into
    /// Generate only a moment later (a double click on Stop starts nothing).
    stopped_at: Option<Instant>,
    /// A message was asked while the field held the user's own text, which stays: the panel
    /// says so, until the field changes.
    kept_typed: bool,
    /// The user's action running in the folder shown, and the one that just went through: its
    /// place says so a moment (`commit::note_done`).
    running: Option<(PathBuf, Op)>,
    /// A changed file's context menu, while open (`file_menu`).
    file_menu: Option<alpaa_ui::PointerMenu>,
    /// The changed files' list as a tab stop, its cursor, and its scroll (`file_keys`).
    changes_focus: FocusHandle,
    /// The file the cursor is on, by its path (a list that changes keeps it on its file),
    /// and its place when last seen (where it stays if the file leaves the list).
    change_cursor: Option<(usize, String)>,
    changes_scroll: gpui::UniformListScrollHandle,
    /// The file whose lines the window shows beside the panel, while it does: marked in the
    /// list, and the arrows show the file they move to.
    diff_mark: Option<(PathBuf, String)>,
    /// The script whose output shows above its row (`scripts`), the end of it as last read, and
    /// the task that reads it again each second.
    script_out: scripts::ScriptOut,
    _script_read: Option<Task<()>>,
    /// The folder's TEMP markers unfolded (`unfinished`): folded at first, the panel calm; the
    /// block as a tab stop, and its cursor (a row, or None: the head).
    unfinished_open: bool,
    unfinished_focus: FocusHandle,
    unfinished_cursor: Option<usize>,
    /// What turns left heavy unfolded (`heavy`): folded at first; the block as a tab stop, and
    /// its cursor (None: the head).
    heavy_open: bool,
    heavy_focus: FocusHandle,
    heavy_cursor: Option<heavy_keys::HeavyCursor>,
    /// The scrolls of the blocks over the actions (`foot`).
    scrolls: foot::Scrolls,
    /// The actions that offer their Undo once they went through (an entry put aside, a commit
    /// taken back): each one's folder, the action, what the notice says, and its Undo. A few.
    undoing: Vec<(PathBuf, Op, String, Op)>,
    /// The resolution whose end the window's notice said (its request's number): said once.
    announced: Option<u64>,
    /// The detail of how the last sync ended, unfolded by a click on its line, for that end only
    /// (`synced_seen`: a new one comes folded); and the block's focus, which its buttons are in.
    sync_open: bool,
    synced_seen: Option<std::sync::Weak<alpaa_engine::git_sync::SyncEnd>>,
    sync_focus: FocusHandle,
    /// The last refused Undo the window was told of.
    refusal_said: Option<std::time::Instant>,
    done: Option<(PathBuf, Op)>,
    _done_clear: Option<Task<()>>,
    branch_filter: Entity<TextArea>,
    branches_open: bool,
    /// The branch row selected with the arrows (Enter takes it), and the list's scroll.
    branch_sel: usize,
    branch_scroll: ScrollHandle,
    /// Git's words in an error too long for the panel, for the middle button's autoscroll.
    /// Allocated once with the view (an `Rc` the area and autoscroll share): one made at each
    /// drawing would be another each frame.
    error_scroll: ScrollHandle,
    /// Where the focus was when the branch picker opened: it goes back there.
    branches_restore: Option<FocusHandle>,
    /// When the picker last closed: the Enter that closed it must not open it again.
    branches_closed: Option<Instant>,
    /// A branch being created in this folder, from this HEAD: once made, it can be taken back.
    creating: Option<(PathBuf, String, Head)>,
    menu: Option<OpenMenu>,
    menu_closed: Option<(MenuKind, Instant)>,
    /// The folders' switcher at the top, and the other actions' trigger at the bottom: tab stops
    /// like buttons.
    switcher: FocusHandle,
    more: FocusHandle,
    _poll: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<GitPanelEvent> for GitPanel {}

impl GitPanel {
    pub fn new(
        model: Entity<Model>,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::git_commit_placeholder)
                .min_lines(2)
                .max_lines(6)
                .submit_on_enter(false)
                .text_size(TextSize::Sm)
        });
        let pr_field = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(alpaa_engine::forge::said::pr_new)
                .min_lines(3)
                .max_lines(6)
                .submit_on_enter(false)
                .text_size(TextSize::Sm)
        });
        let branch_filter = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::git_branch_filter)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Sm)
        });
        let (unfinished_focus, heavy_focus) = (
            cx.focus_handle().tab_stop(true),
            cx.focus_handle().tab_stop(true),
        );
        // Not a tab stop of its own: its buttons are.
        let sync_focus = cx.focus_handle();
        let subs = vec![
            // A block of the foot the keyboard reaches comes into sight when its column hides it
            // (a click focuses it too: the column never moves between the press and the release).
            cx.on_focus_in(&unfinished_focus, window, |this, _, cx| {
                if alpaa_ui::focus_visible(cx) {
                    this.reveal_foot(foot::FootBlock::Unfinished, cx);
                    cx.notify();
                }
            }),
            cx.on_focus_in(&heavy_focus, window, |this, _, cx| {
                if alpaa_ui::focus_visible(cx) {
                    this.reveal_foot(foot::FootBlock::Heavy, cx);
                    cx.notify();
                }
            }),
            cx.on_focus_in(&sync_focus, window, |this, _, cx| {
                if alpaa_ui::focus_visible(cx) {
                    this.reveal_foot(foot::FootBlock::Synced, cx);
                    cx.notify();
                }
            }),
            // Drawn again only when what it shows changed: the conversation's folders, the one
            // shown, or that folder's repository (a message streamed in a thread is not that).
            cx.subscribe(&model, |this: &mut GitPanel, _, ch: &Change, cx| {
                let changed = match ch {
                    Change::List | Change::Thread(_) => this.sync(cx),
                    Change::Git(folder) => {
                        let changed = this.sync(cx);
                        this.on_repo(cx);
                        this.on_draft(folder, cx);
                        this.on_resolved(folder, cx);
                        this.on_refused(folder, cx);
                        this.on_pr(cx);
                        this.on_synced(cx);
                        this.note_done(cx);
                        changed
                            || this.shown.as_ref() == Some(folder)
                            || this
                                .model
                                .read(cx)
                                .repo()
                                .and_then(|repo| repo.synced.as_ref())
                                .is_some_and(|end| end.folder.as_ref() == Some(folder))
                            || this
                                .model
                                .read(cx)
                                .current
                                .as_deref()
                                .and_then(|id| this.model.read(cx).meta(id))
                                .and_then(|meta| meta.in_copy())
                                .is_some_and(|copy| &copy.repo == folder)
                    }
                    _ => false,
                };
                if changed {
                    cx.notify();
                }
            }),
            cx.subscribe(
                &message,
                |this: &mut GitPanel, _, ev: &TextAreaEvent, cx| {
                    if matches!(ev, TextAreaEvent::Submit) {
                        this.commit_next(cx);
                    }
                    this.on_field(ev, cx);
                },
            ),
            cx.subscribe(
                &pr_field,
                |this: &mut GitPanel, _, ev: &TextAreaEvent, cx| this.on_pr_field(ev, cx),
            ),
            // Enter itself comes as `ConfirmItem` (the picker's keymap); Cmd/Ctrl+Enter submits.
            cx.subscribe_in(
                &branch_filter,
                window,
                |this: &mut GitPanel, _, ev: &TextAreaEvent, window, cx| match ev {
                    TextAreaEvent::Submit => this.confirm_branch(window, cx),
                    TextAreaEvent::Cancel => this.close_branches(window, cx),
                    TextAreaEvent::Changed => this.filter_changed(cx),
                    _ => {}
                },
            ),
        ];
        let mut this = GitPanel {
            model,
            open: false,
            active: true,
            seen: Vec::new(),
            shown: None,
            has_conversation: false,
            message,
            pr_field,
            pr_open: false,
            pr_written: None,
            pr_sent: false,
            pr_texts: HashMap::new(),
            messages: HashMap::new(),
            committing: None,
            streaming: None,
            written: None,
            stopped_at: None,
            kept_typed: false,
            running: None,
            file_menu: None,
            changes_focus: cx.focus_handle().tab_stop(true),
            change_cursor: None,
            changes_scroll: gpui::UniformListScrollHandle::new(),
            diff_mark: None,
            script_out: Default::default(),
            _script_read: None,
            unfinished_open: false,
            unfinished_focus,
            unfinished_cursor: None,
            heavy_open: false,
            heavy_focus,
            heavy_cursor: None,
            scrolls: foot::Scrolls::default(),
            undoing: Vec::new(),
            announced: None,
            sync_open: false,
            synced_seen: None,
            sync_focus,
            refusal_said: None,
            done: None,
            _done_clear: None,
            branch_filter,
            branches_open: false,
            branch_sel: 0,
            branch_scroll: ScrollHandle::new(),
            error_scroll: ScrollHandle::new(),
            branches_restore: None,
            branches_closed: None,
            creating: None,
            menu: None,
            menu_closed: None,
            switcher: cx.focus_handle().tab_stop(true),
            more: cx.focus_handle().tab_stop(true),
            _poll: None,
            _subs: subs,
        };
        this.sync(cx);
        this.set_open(open, cx);
        this
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The file whose lines show beside the panel (`folder`, `path`), or none: marked in the
    /// list.
    pub fn diff_mark(&self) -> Option<(&std::path::Path, &str)> {
        self.diff_mark
            .as_ref()
            .map(|(f, p)| (f.as_path(), p.as_str()))
    }

    /// The window shows the lines of this file now (or none).
    pub fn set_diff_mark(&mut self, mark: Option<(PathBuf, String)>, cx: &mut Context<Self>) {
        if self.diff_mark != mark {
            self.diff_mark = mark;
            cx.notify();
        }
    }

    /// Opens or closes the panel; while open, every folder's repository is kept fresh.
    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        self.branches_open = false;
        self.menu = None;
        // A file menu goes with it (dropped: it is drawn no more), the cursor too.
        self.file_menu = None;
        self.change_cursor = None;
        self._poll = open.then(|| {
            cx.spawn(async move |this, cx| {
                let mut tick: u32 = 0;
                loop {
                    let alive = this
                        .update(cx, |this, cx| {
                            if this.active {
                                let op = tick.is_multiple_of(FETCH_EVERY).then_some(Op::Fetch);
                                this.look(op, cx);
                                tick = tick.wrapping_add(1);
                            }
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                    cx.background_executor().timer(LOOK_EVERY).await;
                }
            })
        });
        cx.notify();
    }

    /// The window came to the front, or left it. Back in front, the repositories are looked at
    /// again: they may have moved meanwhile (a commit made in a terminal).
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        if active {
            self.look(None, cx);
        }
    }

    /// Looks at every folder of the conversation, or runs `op` (a fetch) in each; with a fetch,
    /// the forge of the folder shown is asked for its pull request too.
    fn look(&self, op: Option<Op>, cx: &mut Context<Self>) {
        let fetch = op.is_some();
        let m = self.model.read(cx);
        // A main repository inspected from a copy is not an agent working folder, but it still
        // receives the same ordinary looks and refreshes as the folders in the conversation.
        let mut folders = m.folders();
        if let Some(shown) = m.folder().filter(|shown| !folders.contains(shown)) {
            folders.push(shown);
        }
        for folder in folders {
            m.engine.git(folder, op.clone());
        }
        if fetch {
            self.look_pr(cx);
        }
    }

    /// Follows the conversation's folders: one that joins is looked at at once, and the commit
    /// message being written waits aside for its folder when another one is shown. Answers
    /// whether what the panel shows changed.
    fn sync(&mut self, cx: &mut Context<Self>) -> bool {
        let (folders, shown, has_conversation, engine) = {
            let m = self.model.read(cx);
            (
                m.folders(),
                m.folder(),
                m.current.is_some(),
                m.engine.clone(),
            )
        };
        let mut changed = has_conversation != self.has_conversation;
        self.has_conversation = has_conversation;
        if folders != self.seen {
            for f in folders.iter().filter(|f| !self.seen.contains(f)) {
                engine.git(f.clone(), None);
            }
            self.seen = folders;
            changed = true;
        }
        if shown != self.shown {
            if let Some(shown) = shown.as_ref().filter(|shown| !self.seen.contains(shown)) {
                // Owned by the off-thread look; navigation never waits for the periodic poll.
                engine.git(shown.clone(), None);
            }
            // The message being written was for the folder shown before.
            if let Some(f) = self.streaming.take() {
                engine.stop_commit_message(&f);
            }
            // So was the pull request's field: its model stops, its text is kept for it.
            if self.pr_open
                && let Some(old) = self.shown.as_ref()
            {
                engine.stop_pr_message(old);
                // Owned: kept past the field, which is emptied.
                let typed = self.pr_field.read(cx).text().to_string();
                if !typed.trim().is_empty() {
                    // Copied: the map keeps the folder it is for.
                    self.pr_texts.insert(old.clone(), typed);
                }
                self.pr_field.update(cx, |f, cx| f.set_text("", cx));
                self.pr_open = false;
                self.pr_written = None;
                self.pr_sent = false;
            }
            self.written = None;
            let typed = self.message.read(cx).text().to_string();
            if let Some(old) = self.shown.take() {
                if typed.trim().is_empty() {
                    self.messages.remove(&old);
                } else {
                    self.messages.insert(old, typed);
                }
            }
            let back = shown
                .as_ref()
                .and_then(|f| self.messages.remove(f))
                .unwrap_or_default();
            self.message.update(cx, |m, cx| m.set_text(back, cx));
            self.shown = shown;
            self.branches_open = false;
            // An output open was the folder shown before's.
            self.close_script();
            changed = true;
        }
        // A menu lists what was there when it opened.
        if changed {
            self.menu = None;
            // A file menu goes with it (dropped: it is drawn no more), the cursor too.
            self.file_menu = None;
            self.change_cursor = None;
        }
        changed
    }

    /// The user's Refresh: the folder shown fetches as their pull does (their credential setup
    /// may ask, and a failure shows); the others look quietly, as when nobody asks.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (shown, folders, engine) = {
            let m = self.model.read(cx);
            (m.folder(), m.folders(), m.engine.clone())
        };
        for f in folders.into_iter().filter(|f| Some(f) != shown.as_ref()) {
            engine.git(f, Some(Op::Fetch));
        }
        if shown.is_some() {
            self.run(Op::Refresh, cx);
            self.look_pr(cx);
        }
        self.model.update(cx, |m, cx| m.look_for_scripts(true, cx));
    }

    /// A repository changed: a branch just made can be taken back, and a commit that went
    /// through takes its message with it.
    fn on_repo(&mut self, cx: &mut Context<Self>) {
        self.on_created(cx);
        self.on_undoable(cx);
        // The project's scripts looked for with its repository, a few seconds apart at most.
        self.model.update(cx, |m, cx| m.look_for_scripts(false, cx));
        let Some((folder, sent)) = self.committing.clone() else {
            return;
        };
        let went = match self.model.read(cx).repos.get(&folder) {
            Some(repo)
                if repo.busy.is_none()
                    && matches!(repo.last, Some(Op::Commit(_) | Op::CommitPush(_))) =>
            {
                matches!(repo.error, None | Some(GitError::NotPushed(_)))
            }
            _ => return,
        };
        self.committing = None;
        if went {
            if self.shown.as_ref() == Some(&folder) {
                if sent_unchanged(self.message.read(cx).text(), &sent) {
                    self.message.update(cx, |m, cx| m.clear(cx));
                }
            } else if self
                .messages
                .get(&folder)
                .is_some_and(|m| sent_unchanged(m, &sent))
            {
                self.messages.remove(&folder);
            }
        }
        cx.notify();
    }

    fn run(&mut self, op: Op, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.git_run(op, cx));
    }

    /// Opens a menu, or closes it when it is the one open.
    fn toggle_menu(&mut self, kind: MenuKind, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .menu_closed
            .take()
            .is_some_and(|(k, at)| k == kind && at.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        if self.menu.as_ref().is_some_and(|m| m.kind == kind) {
            self.close_menu(window, cx);
            return;
        }
        let entries: Vec<MenuEntry> = match kind {
            MenuKind::Folders => self.folder_entries(cx),
            MenuKind::Actions => self.action_entries(cx),
        };
        if entries.is_empty() {
            return;
        }
        self.close_branches(window, cx);
        let restore = window.focused(cx);
        // The folders' menu as wide as the panel's column: its last entry ("Optimize the
        // instructions") carries its file's size beside it.
        let width = match kind {
            MenuKind::Folders => size::SIDE_PANEL - space::S4 * 2.,
            MenuKind::Actions => size::MENU_WIDTH,
        };
        let menu = cx.new(|cx| Menu::new(entries, window, cx).width(width));
        let dismissed = cx.subscribe_in(
            &menu,
            window,
            |this: &mut GitPanel, _, _: &MenuDismissed, window, cx| this.close_menu(window, cx),
        );
        self.menu = Some(OpenMenu {
            kind,
            menu,
            restore,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.menu.take() {
            self.menu_closed = Some((open.kind, Instant::now()));
            if let Some(f) = open.restore {
                window.focus(&f);
            }
            cx.notify();
        }
    }

    /// The menu of this kind, when it is the one open.
    fn menu_of(&self, kind: MenuKind) -> Option<Entity<Menu>> {
        self.menu
            .as_ref()
            .filter(|m| m.kind == kind)
            .map(|m| m.menu.clone())
    }
}
