//! A changed file's lines, as `git diff` shows them, in the main area beside the git panel: a
//! page, opened by a click on a file of the panel or Enter on its cursor. The panel stays open
//! with the file marked, its arrows change the file shown, Escape goes back to the conversation
//! where it was read (AGENTS.md §3). The lines are read by the engine off the UI thread
//! (`Engine::git_diff`), and read again at each look of the panel at the repository, at the same
//! place (an agent that writes the file). Nothing here acts on the repository.
//!
//! Going from file to file, the one shown stays until the next one's lines come, head and lines
//! swapped together: nothing flashes. A read that takes long says so after a moment.
//!
//! Lines are commented here (`comments`), and the comments sent to an agent.

mod comments;
mod draw;
mod foot;
mod scroll;
mod slots_view;
mod view;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alpaa_engine::git::{Change as FileChange, ChangeKind, Diff, GitError, Probe};
use gpui::{
    Context, Entity, EventEmitter, SharedString, Subscription, Task, UniformListScrollHandle,
};

use crate::model::{Change, Model};
use crate::strings as s;
use crate::thread::Glide;
use comments::{Editor, Slot};
use draw::Drawn;

/// How long a read may take before the page says it is reading (AGENTS.md §3.4).
const SLOW: Duration = Duration::from_millis(150);

/// A read of the engine's, of either kind (as the panel counts it, or against a commit): boxed
/// once per read, so one task awaits either.
type Reading = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Diff, GitError>> + Send>>;

pub enum DiffEvent {
    /// Its button, or Escape: back to the conversation.
    Close,
    /// The comment's field closed: the focus goes back to the page.
    Unfocus,
}

/// The file asked: the conversation's folder it is listed in (its repository as the model holds
/// it), its path from the repository's top, the commit it is read against (a file a model
/// resolved, against the side it was resolved from; None: as the panel counts it), and the number
/// of the asking (a read answering an earlier one is dropped).
struct Asked {
    folder: PathBuf,
    path: String,
    against: Option<String>,
    seq: u64,
    /// The conversation shown when it was asked: its comments show here.
    conv: Option<String>,
}

/// What the head of the page says of the file, made once per read.
struct Head {
    name: SharedString,
    dir: SharedString,
    /// A word on how it changed, when it is not plainly modified.
    kind: Option<&'static str>,
    added: Option<SharedString>,
    removed: Option<SharedString>,
    /// "Renamed from ...".
    from: Option<SharedString>,
    /// The file on the disk and its repository's root, to open in the project's editor at the
    /// first line it changes, else with the system's app (none for a deleted one); the button's
    /// words, which name that editor.
    open: Option<(PathBuf, PathBuf)>,
    open_label: SharedString,
}

/// What shows under the head.
enum Body {
    /// Not read yet: nothing (a local read is quick, no spinner).
    Reading,
    /// Still not read after a moment: said.
    Slow,
    Rows(Drawn),
    /// A sentence in place of the lines.
    Note(&'static str),
    /// Git's words.
    Failed(SharedString),
}

pub struct DiffView {
    model: Entity<Model>,
    asked: Option<Asked>,
    seq: u64,
    head: Option<Head>,
    body: Body,
    /// The head of another file asked, kept until its lines come (the file shown stays).
    pending: Option<Head>,
    /// The diff last drawn: a read again that brings the same draws nothing new.
    last: Option<Diff>,
    /// The look of the repository the body was read at (`Repo::looks`): the next one reads
    /// again.
    read_at: Option<u64>,
    _read: Option<Task<()>>,
    _slow: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    /// A wheel's notch gliding, and the last turn of the wheel (`scroll`).
    glide: Option<Glide>,
    last_wheel: Option<(Instant, bool)>,
    /// The repository and the path of the file whose rows are drawn: its comments'
    /// (`comments`), never the next one's before its rows come.
    drawn_file: Option<(PathBuf, String)>,
    /// The other conversations at work in the repository the comments may go to, with their
    /// titles and whether they are at work (`comments::place`).
    others: Vec<(String, String, bool)>,
    /// The list's rows: the lines read and the comments under them (`comments::place`).
    slots: Vec<Slot>,
    /// The lines picked to comment, rows of the lines read (where Shift began, the far end), and
    /// whether the keys moved them (the cursor's mark then shows, as `:focus-visible`).
    pick: Option<(usize, usize)>,
    pick_seen: bool,
    /// The comment being written, at the page's foot.
    editor: Option<Editor>,
    /// The conversations to send the comments to, when several work in the repository.
    send_menu: Option<alpaa_ui::PointerMenu>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DiffEvent> for DiffView {}

impl DiffView {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let subs = vec![
            cx.subscribe(&model, |this: &mut DiffView, _, ch: &Change, cx| match ch {
                Change::Git(folder) => this.on_look(folder, cx),
                Change::Feedback(id)
                    if this.asked.as_ref().and_then(|a| a.conv.as_ref()) == Some(id) =>
                {
                    this.place(cx)
                }
                // Who works in the repository may have changed.
                Change::List if this.asked.is_some() => this.place(cx),
                _ => {}
            }),
        ];
        DiffView {
            model,
            asked: None,
            seq: 0,
            head: None,
            body: Body::Reading,
            pending: None,
            last: None,
            read_at: None,
            _read: None,
            _slow: None,
            scroll: UniformListScrollHandle::new(),
            glide: None,
            last_wheel: None,
            drawn_file: None,
            others: Vec::new(),
            slots: Vec::new(),
            pick: None,
            pick_seen: false,
            editor: None,
            send_menu: None,
            _subs: subs,
        }
    }

    /// The file shown: the conversation's folder it is listed in, and its path.
    pub fn file(&self) -> Option<(&Path, &str)> {
        self.asked
            .as_ref()
            .map(|a| (a.folder.as_path(), a.path.as_str()))
    }

    /// Shows the lines of `path`, a file of the repository of `folder` (against the commit
    /// `against`, else as the panel counts it), from its top. The file already shown is read
    /// again where it is.
    pub fn show(
        &mut self,
        folder: PathBuf,
        path: String,
        against: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.file() == Some((folder.as_path(), path.as_str()))
            && self.asked.as_ref().is_some_and(|a| a.against == against)
        {
            self.read(cx);
            return;
        }
        self.seq += 1;
        let seq = self.seq;
        // A comment being written keeps its words, on its own file.
        self.take_editor(cx);
        // Copied: the page keeps the conversation it shows the comments of.
        let conv = self.model.read(cx).current.clone();
        if let Some(conv) = &conv {
            self.model.update(cx, |m, cx| m.load_comments(conv, cx));
        }
        self.asked = Some(Asked {
            folder,
            path,
            against,
            seq,
            conv,
        });
        self.glide = None;
        self.pick = None;
        self.pick_seen = false;
        // Nothing shown yet: the new file's head at once, from its top. Else the file shown
        // stays until the new one's lines come.
        let first = self.head.is_none();
        if first {
            self.body = Body::Reading;
            self.last = None;
            self.scroll_home();
        }
        self.read_new(!first, cx);
        // A read that takes long says so, the new file's head over it.
        self._slow = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            let _ = this.update(cx, |this, cx| this.slow(seq, cx));
        }));
        cx.notify();
    }

    /// The asking `seq` still waits for its lines: its head shows, and that it is reading.
    fn slow(&mut self, seq: u64, cx: &mut Context<Self>) {
        if self.asked.as_ref().map(|a| a.seq) != Some(seq) {
            return;
        }
        if let Some(head) = self.pending.take() {
            self.head = Some(head);
            self.body = Body::Reading;
            self.last = None;
            self.scroll_home();
        }
        if matches!(self.body, Body::Reading) {
            self.body = Body::Slow;
            cx.notify();
        }
    }

    /// The page left: nothing is read any more, and the next file opens at its top.
    pub fn hidden(&mut self, cx: &mut Context<Self>) {
        self.take_editor(cx);
        if let Some(conv) = self.asked.as_ref().and_then(|a| a.conv.as_deref()) {
            self.model.update(cx, |m, _| m.forget_comments_sent(conv));
        }
        self.send_menu = None;
        self.drawn_file = None;
        self.pick = None;
        self.slots.clear();
        self.asked = None;
        self.head = None;
        self.pending = None;
        self.body = Body::Reading;
        self.last = None;
        self.read_at = None;
        self._read = None;
        self._slow = None;
        self.glide = None;
        cx.notify();
    }

    /// A look at a repository came: the file shown is read again if it is in it and was read at
    /// an earlier look.
    fn on_look(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else { return };
        if asked.folder != folder {
            return;
        }
        let looks = self.model.read(cx).repos.get(folder).map(|r| r.looks);
        if looks.is_some() && looks != self.read_at {
            self.read(cx);
        }
    }

    /// Reads the file shown again, where it is.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.read_new(false, cx);
    }

    /// Reads the file asked, as the repository lists it now; what shows stays until the lines
    /// come. `switching`: another file was asked, its head waits with its lines.
    fn read_new(&mut self, switching: bool, cx: &mut Context<Self>) {
        let Some(asked) = &self.asked else { return };
        let seq = asked.seq;
        let m = self.model.read(cx);
        let Some(repo) = m.repos.get(&asked.folder) else {
            return;
        };
        let Some(Probe::Repo(status)) = &repo.probe else {
            return;
        };
        self.read_at = Some(repo.looks);
        let opens_in = m.file_opens_in(m.project_key().as_deref());
        // Owned: the file's place, kept with its rows once they come (its comments').
        let file = (status.root.clone(), asked.path.clone());
        // A file read against the side it was resolved from is in conflict again (the
        // resolution taken back): its markers show as the panel counts them.
        let conflicted = status
            .changes
            .iter()
            .any(|c| c.path == asked.path && c.kind == ChangeKind::Conflicted);
        let against = asked.against.as_ref().filter(|_| !conflicted);
        let (head, read, kind) = if let Some(rev) = against {
            let mut head = head(&asked.path, None, &status.root, opens_in);
            head.kind = Some(s::diff_kind_resolved());
            // Owned: the head keeps the file and its repository.
            head.open = Some((
                status.root.join(asked.path.trim_end_matches('/')),
                status.root.clone(),
            ));
            // Owned: the engine's task reads them after this borrow (a path, a commit, a file).
            let read =
                m.engine
                    .git_diff_against(status.root.clone(), rev.clone(), asked.path.clone());
            (head, Box::pin(read) as Reading, ChangeKind::Modified)
        } else {
            let change = status.changes.iter().find(|c| c.path == asked.path);
            let head = head(&asked.path, change, &status.root, opens_in);
            let Some(change) = change else {
                // Committed or put back meanwhile: nothing left to read, said at once.
                self.pending = None;
                self.head = Some(head);
                self.body = Body::Note(s::diff_gone());
                self.last = None;
                self._read = None;
                self.drawn_file = Some(file);
                self.place(cx);
                return;
            };
            // Owned: the engine's task reads them after this borrow (a path and a change).
            let read = m.engine.git_diff(status.root.clone(), change.clone());
            (head, Box::pin(read) as Reading, change.kind)
        };
        if switching {
            self.pending = Some(head);
        } else if self.pending.is_none() {
            self.head = Some(head);
        }
        self._read = Some(cx.spawn(async move |this, cx| {
            let diff = read.await;
            let _ = this.update(cx, |this, cx| this.arrived(seq, kind, file, diff, cx));
        }));
        cx.notify();
    }

    /// The lines of the asking `seq` came (a later asking drops them): with the head that
    /// waited for them, from the top; the same lines as those drawn draw nothing new.
    fn arrived(
        &mut self,
        seq: u64,
        kind: ChangeKind,
        file: (PathBuf, String),
        diff: Result<Diff, GitError>,
        cx: &mut Context<Self>,
    ) {
        if self.asked.as_ref().map(|a| a.seq) != Some(seq) {
            return;
        }
        self.drawn_file = Some(file);
        if let Some(head) = self.pending.take() {
            self.head = Some(head);
            self.last = None;
            self.scroll_home();
        }
        self._slow = None;
        match diff {
            Ok(diff) if self.last.as_ref() == Some(&diff) => {}
            // Git's own words, as the panel says them.
            Err(e) => {
                self.last = None;
                self.body = Body::Failed(super::rows::error_text(&e).into());
                self.place(cx);
            }
            Ok(diff) => {
                self.body = if diff.rows.is_empty() && diff.more_lines + diff.more_files == 0 {
                    Body::Note(match kind {
                        ChangeKind::Renamed => s::diff_only_name(),
                        ChangeKind::Untracked | ChangeKind::Added => s::diff_empty_new(),
                        ChangeKind::Deleted => s::diff_empty_deleted(),
                        _ => s::diff_no_lines(),
                    })
                } else {
                    Body::Rows(draw::drawn(&diff))
                };
                self.last = Some(diff);
                // The lines picked may be other lines now.
                self.pick = None;
                self.place(cx);
            }
        }
        cx.notify();
    }
}

/// The head of a file's page: its name, its folder, its counts in their colors, how it changed.
/// `change` is None once it left the list.
fn head(
    path: &str,
    change: Option<&FileChange>,
    root: &Path,
    opens_in: Option<&'static alpaa_engine::editors::Editor>,
) -> Head {
    let trimmed = path.trim_end_matches('/');
    let (dir, name) = match trimmed.rsplit_once('/') {
        Some((d, n)) => (d, n),
        None => ("", trimmed),
    };
    let kind = change.and_then(|c| match c.kind {
        ChangeKind::Added | ChangeKind::Untracked => Some(s::diff_kind_new()),
        ChangeKind::Deleted => Some(s::diff_kind_deleted()),
        ChangeKind::Conflicted => Some(s::diff_kind_conflict()),
        _ => None,
    });
    let deleted = change.is_some_and(|c| c.kind == ChangeKind::Deleted);
    // Made once per read: the head is drawn in every frame.
    Head {
        name: if path.ends_with('/') {
            format!("{name}/").into()
        } else {
            name.to_string().into()
        },
        dir: dir.to_string().into(),
        kind,
        added: change
            .and_then(|c| c.added)
            .filter(|a| *a > 0)
            .map(|a| format!("+{a}").into()),
        removed: change
            .and_then(|c| c.removed)
            .filter(|r| *r > 0)
            .map(|r| format!("\u{2212}{r}").into()),
        from: change
            .and_then(|c| c.from.as_deref())
            .map(|from| s::diff_renamed().replace("{from}", from).into()),
        // Owned: the head keeps the file and its repository (two paths, once per read).
        open: (change.is_some() && !deleted).then(|| (root.join(trimmed), root.to_path_buf())),
        open_label: match opens_in {
            Some(e) => s::open_in().replace("{name}", e.name).into(),
            None => s::diff_open().into(),
        },
    }
}
