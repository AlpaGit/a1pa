//! a1pa's work handed to another app on this computer (Paseo), in one step the user asks there
//! (docs/STORAGE.md §10): it holds what is new while the turns at work end, then lets the data
//! folder go with a mark in it, `MOVED`, and no front end hosts that folder while the mark stands.
//!
//! The other app starts nothing before it finds the mark and the folder's lock free
//! (`host::held`), and a1pa starts nothing while the mark stands: the two are never at work
//! together, whatever stops in between. Without the mark, a1pa is as it was: whatever cut the
//! move, it goes on at its next start as after any quit.
//!
//! - Holding (`Engine::hold`): no turn begins, no queue is sent, no report handed on, no wake-up
//!   or task run, no goal reviewed (a review under way stops). What runs goes on; what comes is kept where a quit keeps it.
//!   It lasts as long as it is asked again (`LEASE`): an app that dies holding a1pa frees it.
//! - Leaving (`Engine::move_out`): the mark first, then a quit like any other, which keeps the
//!   turns it cuts, the messages with no answer yet and the queues (`leave`, `waits`). Like any
//!   other, it waits for the windows of the agents' private desktop, unless the user chose not to
//!   wait (`Leave::AtOnce`): they close with a1pa.
//! - Back (`come_back`): the mark goes, and what went on elsewhere is told to the next engine
//!   (`BACK`), which does not do it again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use serde::{Deserialize, Serialize};

use crate::conversations::{Out, Queued};
use crate::{Engine, EngineEvent, Inner};

/// The mark: another app has a1pa's work.
pub const MOVED: &str = "moved.json";
/// What that app did before a1pa came back, until the next engine took it in.
const BACK: &str = "back.json";
/// How long a1pa stays held once it is not asked again.
const LEASE: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(30)
};

/// What the mark says.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    /// When a1pa let go (ms since the epoch).
    pub at: i64,
    /// The program and its arguments that show the other app: a1pa started by habit opens it.
    #[serde(default)]
    pub open: Vec<String>,
    /// The program and its arguments that have the other app give the work back: started for that
    /// alone where it does not run. It ends well once a1pa has it again.
    #[serde(default)]
    pub back: Vec<String>,
}

/// What went on in the other app, by conversation.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Back {
    /// Names this return: each conversation is told by it that it took its part, once.
    #[serde(default)]
    pub id: String,
    /// Those it worked in: their turns cut here, their messages waiting and their queues are done.
    #[serde(default)]
    pub went_on: BTreeSet<String>,
    /// What was still to be asked there, in order: a1pa asks it, after what it has kept itself.
    #[serde(default)]
    pub to_send: BTreeMap<String, Vec<String>>,
    /// Where each conversation's wake-ups stand, by their names.
    #[serde(default)]
    pub wakes: BTreeMap<String, BTreeMap<String, Progress>>,
    /// Where the scheduled tasks stand, by their ids.
    #[serde(default)]
    pub tasks: BTreeMap<String, Progress>,
}

/// Where a wake-up or a task stands after its runs in the other app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// Its next run; None: it ran for the last time.
    #[serde(default)]
    pub next: Option<i64>,
    /// The runs left; None: no end by their number.
    #[serde(default)]
    pub left: Option<u32>,
    /// The user paused it there: it is paused here, its next run as it was.
    #[serde(default)]
    pub paused: bool,
}

/// What a conversation keeps of its last return.
// Clone: the meta it is part of is cloned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameBack {
    /// `Back::id`.
    pub id: String,
    /// It went on there, which its journal does not say yet (`Inner::say_went_on`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub to_say: bool,
}

/// Whether another app has the work of the data folder `data`, and what its mark says. One that
/// does not read stands all the same: a1pa never starts on a doubt.
pub fn moved(data: &Path) -> Option<Moved> {
    match std::fs::read(data.join(MOVED)) {
        Ok(bytes) => Some(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            tracing::warn!("{}: {e}", data.join(MOVED).display());
            Some(Moved::default())
        }
    }
}

/// Puts the mark, for the front end that holds the folder.
pub fn mark(data: &Path, open: Vec<String>, back: Vec<String>) -> std::io::Result<()> {
    let moved = Moved {
        at: crate::conversations::now_ms(),
        open,
        back,
    };
    let path = data.join(MOVED);
    crate::saver::write_atomic(&path, &serde_json::to_vec(&moved)?)?;
    crate::saver::sync(&path)
}

/// a1pa takes its work back, with no front end on the folder: `back` is kept for its next engine,
/// then the mark goes.
pub fn come_back(data: &Path, mut back: Back) -> std::io::Result<()> {
    if back.id.is_empty() {
        // Allocated: a name of its own, for an app that gave none.
        back.id = crate::conversations::now_ms().to_string();
    }
    let path = data.join(BACK);
    crate::saver::write_atomic(&path, &serde_json::to_vec(&back)?)?;
    crate::saver::sync(&path)?;
    match std::fs::remove_file(data.join(MOVED)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// What a1pa is still doing while it holds what is new.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Working {
    /// The conversations whose turn is under way.
    pub turns: Vec<Busy>,
    /// What an agent or the user left running in the background (a command, a project's script or
    /// service): it ends with a1pa, unless it says it goes on.
    pub left_running: Vec<Left>,
    /// Windows of the agents' private desktop: a1pa waits for them before it quits.
    pub windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Busy {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    /// The conversation it belongs to; none for a project's service.
    pub id: Option<String>,
    pub title: String,
    /// What it is: a command as typed, a script's name.
    pub what: String,
    /// Since when (ms since the epoch).
    pub since: i64,
    /// It goes on without a1pa (`longrun`), which says its end once it is back: nothing waits
    /// for it.
    #[serde(default)]
    pub goes_on: bool,
}

/// How a1pa quits once another app has its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leave {
    /// Once the windows its agents opened are closed.
    AfterWindows,
    AtOnce,
}

impl Inner {
    /// Whether nothing new begins: the engine lets its folder go, or is held for a move.
    pub(crate) fn holds(&self) -> bool {
        self.leaving() || self.held_until.lock().is_some()
    }

    /// What was held begins again, as at a start: each conversation's messages with no answer,
    /// its queue, its reports, then the wake-ups and tasks that came due.
    fn let_begin(self: &Arc<Self>) {
        if self.held_until.lock().take().is_none() || self.leaving() {
            return;
        }
        tracing::info!("moving: held no more, what waited begins");
        // Shared handles release the map's lock before a turn takes a conversation's.
        let chats: Vec<_> = self.chats.lock().values().map(Arc::clone).collect();
        for chat in &chats {
            crate::chat::kick(self, chat);
            if !self.at_work(&chat.id) {
                self.release_queue(&chat.id);
                crate::goal::review_after(self, chat);
            }
        }
        // One not open opens to send the queue that came meanwhile.
        // Allocated: a few ids, past the list's lock.
        let queued: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none() && !m.queue.is_empty())
            .map(|m| m.id.clone())
            .filter(|id| !chats.iter().any(|c| c.id == *id))
            .collect();
        for id in queued {
            // Shared with the task that opens it.
            let inner = Arc::clone(self);
            self.rt.spawn(async move {
                let _ = inner.chat(&id).await;
            });
        }
        // Allocated: the few conversations with reports to hand on, out of the list's lock.
        let mail: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none() && m.mail.iter().any(|x| x.at.is_none()))
            .map(|m| m.id.clone())
            .collect();
        for id in mail {
            crate::subchats::mail::arm(self, &id, Duration::ZERO);
        }
        let wakes =
            crate::wake::soonest_iter(self.convs.lock().iter(), |id| !self.shared.is_elsewhere(id));
        self.arm_wakes(wakes);
        self.emit_schedules();
    }

    fn working(&self) -> Working {
        // Shared handles release the map's lock before each conversation's.
        let chats: Vec<_> = self.chats.lock().values().map(Arc::clone).collect();
        let mut busy: BTreeSet<String> = chats
            .iter()
            .filter(|c| {
                let st = c.st.lock();
                st.busy || st.following > 0
            })
            // Owned: said past the conversations' locks.
            .map(|c| c.id.clone())
            .collect();
        // A message on its way to the journal is a moment's work.
        busy.extend(self.lanes.lock().keys().cloned());
        let convs = self.convs.lock();
        let title = |id: &str| convs.get(id).map(|m| m.title.clone()).unwrap_or_default();
        let mut left_running: Vec<Left> = Vec::new();
        for (id, job, goes_on) in self.jobs.all() {
            left_running.push(Left {
                title: title(&id),
                id: Some(id),
                what: job.what,
                since: job.since,
                goes_on,
            });
        }
        for run in self.script_runs() {
            if run.state.running() {
                left_running.push(Left {
                    id: None,
                    title: run.root.display().to_string(),
                    what: run.name,
                    since: run.started,
                    goes_on: false,
                });
            }
        }
        left_running.sort_by_key(|l| l.since);
        Working {
            turns: busy
                .into_iter()
                .map(|id| Busy {
                    title: title(&id),
                    id,
                })
                .collect(),
            left_running,
            // One that cannot be listed counts: the quit would wait for it too.
            windows: !matches!(crate::bench::has_windows(), Ok(false)),
        }
    }

    /// What another app told as it gave the work back is taken in, before anything goes on. Each
    /// conversation's part and the word that it is done are one write, and the file goes once all
    /// are on the disk: cut anywhere, the next start does the rest, and nothing twice.
    pub(crate) fn take_back(self: &Arc<Self>) {
        let path = self.paths.data.join(BACK);
        if let Ok(bytes) = std::fs::read(&path) {
            match serde_json::from_slice::<Back>(&bytes) {
                Ok(back) => {
                    if self.take_in(back) {
                        // At once, not with the next batch: until it goes it is taken in again.
                        if let Err(e) = std::fs::remove_file(&path) {
                            tracing::warn!("{}: {e}", path.display());
                        }
                    } else {
                        tracing::error!("moving: the return is not all written, it stays to do");
                    }
                }
                Err(e) => tracing::error!("{}: {e}", path.display()),
            }
        }
        // Allocated: the few conversations to open, whose opening says it (`say_went_on`).
        let unsaid: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.came_back.as_ref().is_some_and(|b| b.to_say))
            .map(|m| m.id.clone())
            .collect();
        if unsaid.is_empty() {
            return;
        }
        // Shared with the task that opens them, which outlives the start.
        let inner = Arc::clone(self);
        self.rt.spawn(async move {
            for id in unsaid {
                let _ = inner.chat(&id).await;
            }
        });
    }

    /// Whether all of `back` is on the disk.
    fn take_in(&self, mut back: Back) -> bool {
        // Allocated: the conversations it names, each once.
        let ids: BTreeSet<String> = back
            .went_on
            .iter()
            .chain(back.to_send.keys())
            .chain(back.wakes.keys())
            .cloned()
            .collect();
        // What waited here goes first, and is gone from the disk before any conversation says it took
        // its part: cut in between, all of it is done again, and no old turn comes back.
        let took =
            |m: &crate::conversations::Meta| m.came_back.as_ref().is_some_and(|b| b.id == back.id);
        for id in &back.went_on {
            if self.convs.lock().get(id).is_some_and(|m| !took(m)) {
                self.waits.done(id, &self.saver);
            }
        }
        let forgotten = self.waits.flush(&self.saver);
        let mut written: Vec<PathBuf> = Vec::with_capacity(ids.len());
        for id in &ids {
            let mut convs = self.convs.lock();
            let Some(m) = convs.get(id) else {
                continue;
            };
            if m.came_back.as_ref().is_some_and(|b| b.id == back.id) {
                continue;
            }
            let went_on = back.went_on.contains(id);
            let to_send = back.to_send.remove(id).unwrap_or_default();
            let wakes = back.wakes.remove(id).unwrap_or_default();
            convs.update(id, |m| {
                if went_on {
                    m.queue.clear();
                    m.sending.clear();
                    m.mail.clear();
                }
                m.queue
                    .extend(to_send.into_iter().map(|t| Queued::new(Out::text(t))));
                m.wakes.retain_mut(|w| match wakes.get(&w.name) {
                    None => true,
                    Some(Progress { paused: true, .. }) => {
                        w.paused = true;
                        true
                    }
                    Some(Progress { next: None, .. }) => false,
                    Some(&Progress {
                        next: Some(next),
                        left,
                        ..
                    }) => {
                        (w.next, w.left, w.waiting) = (next, left, false);
                        true
                    }
                });
                m.came_back = Some(CameBack {
                    // Owned: kept with the conversation until its next return. None while what
                    // waited could not be forgotten: the next start takes it all in again.
                    id: match forgotten || !went_on {
                        true => back.id.clone(),
                        false => String::new(),
                    },
                    to_say: went_on,
                });
            });
            written.push(convs.dir(id).join("meta.json"));
        }
        let tasks = self.schedules.go_on_from(&back.tasks);
        written.extend(tasks);
        self.saver.flush();
        forgotten && written.iter().all(|path| self.saver.settled(path))
    }

    /// Conversation `chat` opens: that it went on elsewhere is said once, before its queue goes.
    pub(crate) fn say_went_on(&self, chat: &crate::chat::Chat) {
        let to_say =
            |m: &crate::conversations::Meta| m.came_back.as_ref().is_some_and(|b| b.to_say);
        if !self.convs.lock().get(&chat.id).is_some_and(to_say) {
            return;
        }
        match chat.logged(|mem| mem.push(vec![NewMsg::new(Kind::Note, NOTE)])) {
            Ok(roots) => self.emit(EngineEvent::Logged {
                // Owned: the event leaves the engine.
                id: chat.id.clone(),
                roots,
            }),
            Err(e) => {
                tracing::warn!("conversation {}: its note: {e}", chat.id);
                return;
            }
        }
        self.convs.lock().update(&chat.id, |m| {
            if let Some(back) = &mut m.came_back {
                back.to_say = false;
            }
        });
    }
}

/// Said in a conversation that went on elsewhere: to its model too, in English.
pub const NOTE: &str = "This conversation went on in Paseo for a while. What was said and done \
there is not here: check the present state of the files before you go on.";

impl Engine {
    /// What works now, nothing held.
    pub fn working(&self) -> Working {
        self.inner.working()
    }

    /// Holds what is new from now on, or a while longer: what a1pa still does. The app that moves
    /// the work asks again until nothing works, or frees a1pa (`release`).
    pub fn hold(&self) -> Working {
        let until = Instant::now() + LEASE;
        if self.inner.held_until.lock().replace(until).is_none() {
            tracing::info!("moving: held, nothing new begins");
            // A goal's reviewer changes nothing yet and may wait hours for a service: the one that
            // goes on reviews again.
            // Shared handles release the map's lock before each conversation's.
            let chats: Vec<_> = self.inner.chats.lock().values().map(Arc::clone).collect();
            for chat in &chats {
                self.inner.goal_leave(chat);
            }
            // Shared: the watch ends with the engine or the hold.
            let weak = Arc::downgrade(&self.inner);
            self.inner.rt.spawn(async move {
                loop {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let Some(until) = *inner.held_until.lock() else {
                        return;
                    };
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        inner.let_begin();
                        return;
                    }
                    drop(inner);
                    tokio::time::sleep(left).await;
                }
            });
        }
        self.inner.working()
    }

    /// The move is given up: what was held begins.
    pub fn release(&self) {
        self.inner.let_begin();
    }

    /// Another app has the work from now on: the mark is put, then the front end that hosts
    /// quits. Why not, in the system's words, a1pa then going on.
    pub fn move_out(
        &self,
        open: Vec<String>,
        back: Vec<String>,
        leave: Leave,
    ) -> Result<(), String> {
        // Nothing begins between the mark and the quit, however long that one takes.
        *self.inner.held_until.lock() = Some(Instant::now() + Duration::from_secs(86_400));
        if let Err(e) = mark(&self.inner.paths.data, open, back) {
            self.inner.let_begin();
            return Err(e.to_string());
        }
        tracing::info!("moving: the work goes to another app");
        // Never taken back: asked at once while a quit waits for windows, that quit goes on.
        if leave == Leave::AtOnce {
            self.inner.leaves_at_once.store(true, Ordering::Release);
        }
        self.inner.emit(EngineEvent::MovedOut);
        Ok(())
    }

    /// Whether the quit under way waits for no window: the user moves the work now.
    pub fn leaves_at_once(&self) -> bool {
        self.inner.leaves_at_once.load(Ordering::Acquire)
    }
}

/// Shows the app the mark of `data` names, for an a1pa started by habit: whether it could.
pub fn show(moved: &Moved) -> bool {
    program(&moved.open).is_some_and(|mut cmd| cmd.spawn().is_ok())
}

/// Asks the other app for the work back, and waits: whether it ended well. Then the mark is gone.
pub fn ask_back(data: &Path) -> bool {
    let asked = moved(data).and_then(|moved| program(&moved.back));
    asked.is_some_and(|mut cmd| cmd.status().is_ok_and(|s| s.success())) && moved(data).is_none()
}

/// Whoever has the work that moved, or is giving it back, holds this lock of the data folder for as
/// long as it lives: a process that dies lets go of it. The other app takes it before it reads the
/// mark, and a1pa where it goes on without that app. A SQLite file, as both have SQLite and neither
/// needs more: its exclusive transaction is a lock of the system's.
const WORK_LOCK: &str = "moved.lock.db";

pub struct WorkLock(#[allow(dead_code)] rusqlite::Connection);

/// The lock, unless another holds it.
pub fn lock_work(data: &Path) -> Option<WorkLock> {
    let take = || -> rusqlite::Result<rusqlite::Connection> {
        let db = rusqlite::Connection::open(data.join(WORK_LOCK))?;
        db.busy_timeout(Duration::ZERO)?;
        db.execute_batch("BEGIN EXCLUSIVE")?;
        Ok(db)
    };
    match take() {
        Ok(db) => Some(WorkLock(db)),
        Err(e) => {
            tracing::info!("moving: the work is held: {e}");
            None
        }
    }
}

/// A program of the other app's, which shows no console and reads nothing.
fn program(words: &[String]) -> Option<std::process::Command> {
    let (program, args) = words.split_first()?;
    let mut cmd = std::process::Command::new(PathBuf::from(program));
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // It has a1pa opened again: whoever reads this command's output waits for no other end.
        crate::command_line::hosted::own_handles();
        // CREATE_NO_WINDOW: no console flashes for it.
        cmd.creation_flags(0x0800_0000);
    }
    Some(cmd)
}

#[cfg(test)]
mod tests;
