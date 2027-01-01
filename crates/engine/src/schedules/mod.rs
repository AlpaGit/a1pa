//! Scheduled tasks: at its time, a task opens a new conversation with its instruction, in its
//! folders, on its model and mode, titled with its name and the moment (`said::run_title`). The
//! user sets one in the settings, the palette or by `/schedule` (`/planifier`); an agent by the
//! tool `schedule_chat`, and then each run is a child of its conversation, reporting there
//! (`subchats`). A run reads and goes on like any other conversation, and goes with the settled
//! ones once its first turn ended well, unless the task says otherwise. One missed while a1pa
//! was closed runs once when it opens again, and its line says so. Kept in one small file for
//! all (`<data>/schedules.json`), absent while there is none; one alarm armed for the soonest,
//! on the wall clock.

pub mod prompt;
pub mod said;
#[cfg(test)]
mod tests;
pub mod when;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Mode, Pick};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::conversations::{Out, Queued, now_ms};
use crate::saver::Saver;
use crate::wake::cadence::{self, Every, Zone};
use crate::{Engine, EngineEvent, Inner};

/// Past its time by more than this when it runs, and due before this engine began: it was missed
/// while a1pa was closed, and its line says it came late.
const LATE_MS: i64 = 2 * 60_000;

/// A scheduled task. Cloned with the list it is part of, which every interface keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    /// When it runs, as the user wrote it: its field shows it again (`when::read` reads it).
    pub when: String,
    pub every: Every,
    /// What each run is asked; empty: it waits for its instruction, and does not run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The folders its runs work in (none: a chat).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<PathBuf>,
    /// What its runs run on; None: what a new conversation in its folders takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
    /// How freely its runs' coding agent acts; None: as the settings say. One a newer version
    /// wrote reads as none.
    #[serde(
        default,
        deserialize_with = "crate::conversations::lenient_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub mode: Option<Mode>,
    /// Runs left; None: no end by count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<u32>,
    /// No run after this moment (ms); None: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// When it runs next (ms); None: it ended (its count spent, its end past).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Each run goes with the settled ones once its first turn ended well. Not written while
    /// true, its default.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub settle: bool,
    /// The conversation whose agent scheduled it: each run is that one's child, and reports
    /// there. None: the user's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Its last run came late, missed while a1pa was closed: said on its line until the next.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
}

fn yes() -> bool {
    true
}

fn is_yes(v: &bool) -> bool {
    *v
}

impl Schedule {
    /// Whether it runs at its time: an instruction, not paused, not ended.
    pub fn runs(&self) -> bool {
        !self.paused && self.next.is_some() && !self.text.trim().is_empty()
    }
}

/// A conversation one run of a scheduled task opened: its task, the moment it was due (its
/// receipt: a run is never opened twice for one moment), and whether it goes with the settled
/// ones once its first turn ended well. Written as `[of, at, settle]`.
// Clone: the meta it is part of is cloned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(String, i64, bool)", into = "(String, i64, bool)")]
pub struct Run {
    pub of: String,
    pub at: i64,
    pub settle: bool,
}

impl From<(String, i64, bool)> for Run {
    fn from((of, at, settle): (String, i64, bool)) -> Run {
        Run { of, at, settle }
    }
}

impl From<Run> for (String, i64, bool) {
    fn from(r: Run) -> (String, i64, bool) {
        (r.of, r.at, r.settle)
    }
}

/// A run as this version reads it: one of another shape reads as none (logged), and the rest
/// of the meta still reads.
pub(crate) fn lenient_run<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Run>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    match serde_json::from_value::<Option<Run>>(v) {
        Ok(run) => Ok(run),
        Err(e) => {
            tracing::warn!("the run of a scheduled task does not read: {e}");
            Ok(None)
        }
    }
}

/// A `/schedule` sent again within this time of the first finds the task it made.
const AGAIN_MS: i64 = 2 * 60_000;

/// When a task was made, read in its id (`conversations::new_id`: the moment in hex first).
fn made_at(id: &str) -> Option<i64> {
    i64::from_str_radix(id.get(..12)?, 16).ok()
}

/// Why a task's "when" or instruction is not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The words do not read as a time.
    When,
    /// It would never run (a cron line that never matches, an end already past).
    Never,
    NoText,
}

/// What an interface changes of a task.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Edit {
    Name(String),
    Text(String),
    /// When it runs, as written (`when::read`).
    When(String),
    Folders(Vec<PathBuf>),
    Pick(Option<Pick>),
    Mode(Option<Mode>),
    Settle(bool),
    Paused(bool),
}

/// Task `s` takes `words` as its time, read at `now`; Err: why not (words left after the time
/// do not read), and it is left as it was.
fn set_when(s: &mut Schedule, words: &str, now: i64, zone: &impl Zone) -> Result<(), Refused> {
    let (w, head, rest) = when::read(words, now, zone).ok_or(Refused::When)?;
    if !rest.trim().is_empty() {
        return Err(Refused::When);
    }
    take_when(s, w, head, now, zone)
}

/// Task `s` takes time `w`, written `head`, from `now` on; Err: it would never run.
pub(crate) fn take_when(
    s: &mut Schedule,
    w: when::When,
    head: String,
    now: i64,
    zone: &impl Zone,
) -> Result<(), Refused> {
    let next = cadence::next(&w.every, now, zone).ok_or(Refused::Never)?;
    if w.until.is_some_and(|u| next > u) || w.runs == Some(0) {
        return Err(Refused::Never);
    }
    s.when = head;
    s.every = w.every;
    s.left = w.runs;
    s.until = w.until;
    s.next = Some(next);
    s.late = false;
    Ok(())
}

/// After a run of task `s` due at `due`, at `now`: its next run (None: it ended) and its runs
/// left. Whole periods on from `due`, so a run that came late never shifts the ones after it.
pub(crate) fn after_run(
    s: &Schedule,
    due: i64,
    now: i64,
    zone: &impl Zone,
) -> (Option<i64>, Option<u32>) {
    let left = s.left.map(|n| n.saturating_sub(1));
    let next = cadence::after(&s.every, due, now, zone);
    let ended = left == Some(0) || next.is_none_or(|n| s.until.is_some_and(|u| n > u));
    (if ended { None } else { next }, left)
}

/// The tasks, the file that keeps them, and the alarm of the soonest.
pub(crate) struct Book {
    path: PathBuf,
    list: Mutex<Vec<Schedule>>,
    /// Entries of another shape (a newer version's), written back as they were after the
    /// others: never lost by a write of this version.
    kept: Vec<serde_json::Value>,
    saver: Arc<Saver>,
    /// The armed wake-up for the soonest run, and what cancels it.
    alarm: Mutex<Option<(i64, CancellationToken)>>,
    /// Held while tasks run (due or run now) and while a branch takes over its conversation's
    /// tasks: two alarms that fire together run each task once, and a run never starts under the
    /// owner a branch just took its task from.
    pub(crate) running: Mutex<()>,
    /// When this engine began: a run due before it was missed while a1pa was closed.
    since: i64,
}

impl Book {
    /// The tasks kept in `data`: none without the file. A file that does not read is put aside
    /// (`schedules.unread.json`, logged), never written over; an entry of another shape is kept
    /// as it is, the others read.
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> Book {
        let path = data.join("schedules.json");
        let (mut list, mut kept) = (Vec::new(), Vec::new());
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) {
                Ok(all) => {
                    for v in all {
                        // Cloned: kept as it was if it does not read (a few hundred bytes).
                        match serde_json::from_value::<Schedule>(v.clone()) {
                            Ok(s) => list.push(s),
                            Err(e) => {
                                tracing::warn!(
                                    "a scheduled task does not read, kept as it is: {e}"
                                );
                                kept.push(v);
                            }
                        }
                    }
                }
                Err(e) => {
                    let aside = data.join("schedules.unread.json");
                    tracing::warn!("the scheduled tasks do not read ({e}): put aside");
                    if let Err(e) = std::fs::rename(&path, &aside) {
                        tracing::warn!("the scheduled tasks could not be put aside: {e}");
                    }
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("the scheduled tasks could not be read: {e}"),
        }
        Book {
            path,
            list: Mutex::new(list),
            kept,
            saver,
            alarm: Mutex::new(None),
            running: Mutex::new(()),
            since: now_ms(),
        }
    }

    /// How many tasks will run (`Schedule::runs`), counted under the list's lock.
    pub(crate) fn running(&self) -> usize {
        self.list.lock().iter().filter(|s| s.runs()).count()
    }

    pub(crate) fn get(&self) -> Vec<Schedule> {
        // Copied: what the caller keeps (a few tasks).
        self.list.lock().clone()
    }

    /// When the soonest task runs, resolved in O(log N) per task directly against `convs`,
    /// borrowing the schedule list under its leaf lock without cloning it.
    pub(crate) fn soonest_in_convs(
        &self,
        convs: &crate::conversations::Conversations,
    ) -> Option<i64> {
        let list = self.list.lock();
        soonest_run(&list, |by| {
            convs
                .get(by)
                .is_some_and(|m| m.trashed.is_none() && !m.ended)
        })
    }

    /// The tasks go on from where another app left them (`moving`), never back to a run already
    /// done: told twice, it changes nothing more. The file written, if any changed.
    pub(crate) fn go_on_from(
        &self,
        progress: &std::collections::BTreeMap<String, crate::moving::Progress>,
    ) -> Option<PathBuf> {
        let changed = self.change(|list| {
            let mut changed = false;
            for s in list.iter_mut() {
                let Some(p) = progress.get(&s.id) else {
                    continue;
                };
                if p.paused {
                    changed |= !s.paused;
                    s.paused = true;
                } else if s.next.is_some_and(|next| p.next.is_none_or(|n| n > next)) {
                    (s.next, s.left) = (p.next, p.left);
                    changed = true;
                }
            }
            (changed, changed)
        });
        // Owned: the caller asks later whether it is written.
        changed.then(|| self.path.clone())
    }

    /// Changes the tasks by `f`, written off the caller's thread when it says they changed; the
    /// file gone when none is left.
    fn change<R>(&self, f: impl FnOnce(&mut Vec<Schedule>) -> (bool, R)) -> R {
        let (bytes, r) = {
            let mut list = self.list.lock();
            let (changed, r) = f(&mut list);
            if !changed {
                return r;
            }
            let bytes = match list.is_empty() && self.kept.is_empty() {
                true => None,
                false => {
                    // Allocated: the file's entries, this version's then the others, per write.
                    let mut all: Vec<serde_json::Value> = list
                        .iter()
                        .filter_map(|s| serde_json::to_value(s).ok())
                        .collect();
                    // Cloned: the entries of another shape stay in the book for the next write.
                    all.extend(self.kept.iter().cloned());
                    serde_json::to_vec(&all).ok()
                }
            };
            (bytes, r)
        };
        match bytes {
            // Owned by the saver, which writes later.
            Some(bytes) => self.saver.put(self.path.clone(), bytes),
            None => self.saver.remove(self.path.clone()),
        }
        r
    }
}

impl Inner {
    /// Tells every interface the tasks, and arms the alarm of the soonest run.
    pub(crate) fn emit_schedules(&self) {
        let list = self.schedules.get();
        let soonest = {
            let convs = self.convs.lock();
            soonest_run(&list, |by| {
                convs
                    .get(by)
                    .is_some_and(|m| m.trashed.is_none() && !m.ended)
            })
        };
        self.emit(EngineEvent::Schedules(list));
        self.arm_schedules(soonest);
    }

    /// Arms the alarm for `soonest` (a time already past runs at once: one missed while a1pa
    /// was closed), unless it is armed for that time already.
    pub(crate) fn arm_schedules(&self, soonest: Option<i64>) {
        let mut armed = self.schedules.alarm.lock();
        if armed.as_ref().map(|(at, _)| *at) == soonest {
            return;
        }
        if let Some((_, old)) = armed.take() {
            old.cancel();
        }
        let Some(at) = soonest else {
            return;
        };
        // A weak handle: an engine shut down meanwhile is not kept alive by a task days away.
        let Some(me) = self.me.get().cloned() else {
            return;
        };
        let token = CancellationToken::new();
        // Cloned: the armed alarm and its task each hold the token.
        *armed = Some((at, token.clone()));
        self.rt.spawn(async move {
            tokio::select! {
                _ = crate::limits::sleep_until_system(at) => {}
                _ = token.cancelled() => return,
            }
            if let Some(inner) = me.upgrade() {
                inner.schedules_due();
            }
        });
    }

    /// The tasks due now run, each once, however many of its times were missed; one engine
    /// alarm at a time (another fired meanwhile finds them run).
    fn schedules_due(self: &Arc<Self>) {
        let _running = self.schedules.running.lock();
        *self.schedules.alarm.lock() = None;
        if self.holds() {
            return;
        }
        let now = now_ms();
        // Copied: the tasks due, run one by one below (each changes the list).
        let due: Vec<Schedule> = self
            .schedules
            .get()
            .into_iter()
            .filter(|s| s.runs() && s.next.is_some_and(|n| n <= now))
            .collect();
        for s in &due {
            self.run_due(s, now);
        }
        self.emit_schedules();
    }

    /// Task `s`'s run due now: its conversation opened (none past its end), then its next time,
    /// or its end. Late when it was due before this engine began.
    fn run_due(self: &Arc<Self>, s: &Schedule, now: i64) {
        let Some(due) = s.next else {
            return;
        };
        let refused = if s.until.is_none_or(|u| now <= u) {
            match self.start_run(s, due) {
                // The conversation that scheduled it is gone: it waits for it to come back.
                Ok(None) if s.by.is_some() => return,
                // This occurrence is explicitly refused, never held for a later free slot.
                Err(why) => Some(why),
                _ => None,
            }
        } else {
            None
        };
        let late = refused.is_none() && due < self.schedules.since && now - due > LATE_MS;
        let (next, left) = after_run(s, due, now, &cadence::System);
        self.schedules.change(|list| {
            // Changed meanwhile (edited, removed): left as it is now.
            match list
                .iter_mut()
                .find(|x| x.id == s.id && x.next == Some(due))
            {
                Some(x) => {
                    (x.next, x.left, x.late) = (next, left, late);
                    (true, ())
                }
                None => (false, ()),
            }
        });
        // The occurrence is advanced before reporting the refusal; a report never precedes
        // the state that prevents an immediate or delayed replay of that instruction.
        if let Some(why) = refused {
            self.run_refused(s, &why);
        }
    }

    /// Opens the conversation of task `s`'s run due at `at` and hands it the instruction: the
    /// user's own as the user's message, an agent's as its child's task. The run of that moment
    /// already opened (an engine that stopped before its task was written again) is that one,
    /// never opened twice. Ok(None): its owner is gone. Err: this occurrence was refused.
    pub(crate) fn start_run(
        self: &Arc<Self>,
        s: &Schedule,
        at: i64,
    ) -> Result<Option<String>, String> {
        // Owner lookup, admission and creation share the durable end's lock.
        let launch = self.subchats.launching.lock();
        let done = self
            .convs
            .lock()
            .iter()
            .find(|m| m.run.as_ref().is_some_and(|r| r.of == s.id && r.at == at))
            // Owned: the receipt's id outlives this metadata borrow.
            .map(|m| m.id.clone());
        if done.is_some() {
            return Ok(done);
        }
        let owner = s.by.as_deref().map(|by| {
            self.convs
                .lock()
                .get(by)
                .filter(|m| m.trashed.is_none() && !m.ended)
                // Copied: the title goes into the child's task.
                .map(|m| m.title.clone())
        });
        let owner = match owner {
            Some(None) => return Ok(None),
            Some(Some(title)) => Some(title),
            None => None,
        };
        let pick = {
            let cfg = self.config.read();
            s.pick
                .as_ref()
                .filter(|p| cfg.connector(&p.connector).is_some())
                // Cloned: the run's meta keeps its own pick.
                .map(|p| self.offered_pick(&cfg, p.clone()))
        };
        let pick = pick.or_else(|| self.pick_in(&s.folders));
        // Permanent model redirects run first and pin the exact target account; otherwise an
        // agent's scheduled run picks among the provider's accounts (`chat::switch::started`).
        let (pick, redirected) = match pick {
            Some(p) => match crate::redirect::resolve_inner(self, &p) {
                Some(target) => (Some(target), true),
                None if s.by.is_some() => {
                    let first = s.folders.first().map(std::path::PathBuf::as_path);
                    (
                        Some(crate::chat::switch::started::account(self, &p, first).unwrap_or(p)),
                        false,
                    )
                }
                None => (Some(p), false),
            },
            None => (None, false),
        };
        // Agent-owned runs are children: execution permissions, bounded by the parent now.
        let mode = match s.by.as_deref() {
            Some(by) => Some(crate::subchats::launch_mode(
                self.mode_of(by),
                Some(s.mode.unwrap_or(self.config.read().default_mode)),
            )),
            None => s.mode,
        };
        // Looked for and made under one lock: two callers never both open it.
        let id = {
            if let Some(by) = s.by.as_deref() {
                self.admit_subagent(by)?;
            }
            let mut convs = self.convs.lock();
            // Cloned: the run's meta keeps its own folders.
            let m = convs.create(pick, None, said::run_title(&s.name, at), s.folders.clone());
            convs.update(&m.id, |m| {
                m.run = Some(Run {
                    // Owned: the run keeps the id of its task.
                    of: s.id.clone(),
                    at,
                    settle: s.settle,
                });
                m.mode = mode;
                // Owned: the child keeps who scheduled it.
                m.launched_by = s.by.clone();
                if redirected {
                    m.by_hand = true;
                }
                // Its task in its meta from its first write: a crash never leaves the run (its
                // receipt) made without it. An agent's as its child's task, the user's as their
                // message, queued (a queue left on disk goes at the next start).
                match (&owner, s.by.as_deref()) {
                    (Some(title), Some(by)) => {
                        m.mail
                            .push(crate::conversations::Mail::new(prompt::run_task(
                                title, by, s,
                            )))
                    }
                    // Cloned: the message goes to the journal, the task keeps its instruction.
                    _ => m
                        .queue
                        .push(Queued::sent_by(Out::text(s.text.clone()), None)),
                }
            });
            m.id
        };
        drop(launch);
        self.emit_conversations();
        if owner.is_some() && s.by.is_some() {
            crate::subchats::mail::arm(self, &id, Duration::ZERO);
        } else {
            self.release_queue(&id);
        }
        Ok(Some(id))
    }

    /// Both a durable report for the scheduling agent and an immediate line for the user.
    fn run_refused(self: &Arc<Self>, s: &Schedule, why: &str) {
        let Some(by) = s.by.as_deref() else { return };
        // Owned: the mail survives a restart and includes the exact admission reason.
        self.post_mail(by, format!("Scheduled task \"{}\" did not start. This occurrence was skipped, not queued for later.\n{why}", s.name));
        self.emit(EngineEvent::Failure {
            // Owned: the event crosses to each interface.
            id: by.to_string(),
            failure: crate::Failure {
                kind: crate::FailureKind::Unknown,
                text: said::schedule_capacity_refused().replace("{name}", &s.name),
                connector: None,
            },
        });
    }

    /// The user wrote in conversation `id`: a run of a task is theirs from now on, never put
    /// away at the end of their turn.
    pub(crate) fn run_taken(&self, id: &str) {
        let mut convs = self.convs.lock();
        if convs
            .get(id)
            .is_some_and(|m| m.run.as_ref().is_some_and(|r| r.settle))
        {
            convs.update(id, |m| {
                if let Some(run) = m.run.as_mut() {
                    run.settle = false;
                }
            });
        }
    }

    /// A turn of conversation `id` ended: a run that goes with the settled ones when its first
    /// turn ended well does now (`done`: nothing else comes after it, no goal reviewing it), or
    /// no longer will once the user stopped it or it failed in a way only someone can repair
    /// (it waits for them, never hidden). A turn that tries again by itself changes nothing.
    pub(crate) fn schedule_turn_ended(&self, id: &str, stopped: bool, failed: bool, done: bool) {
        let settles = {
            let convs = self.convs.lock();
            let Some(m) = convs.get(id) else {
                return;
            };
            if !m.run.as_ref().is_some_and(|r| r.settle) {
                return;
            }
            match (
                stopped || failed,
                done && m.queue.is_empty() && m.mail.is_empty(),
            ) {
                (true, _) => false,
                (false, true) => true,
                // Another turn comes, or it tries again: its end decides.
                (false, false) => return,
            }
        };
        self.convs.lock().update(id, |m| {
            if let Some(run) = m.run.as_mut() {
                run.settle = false;
            }
            if settles {
                m.settled = true;
                m.back = None;
            }
        });
        self.emit_conversations();
    }

    /// Moves agent-owned scheduled tasks from `from` to continuation branch `to` so future runs
    /// report to the branch the user moved on in: whether one moved (the caller tells them).
    pub(crate) fn handoff_schedules(&self, from: &str, to: &str) -> bool {
        self.schedules.change(|list| {
            let mut moved = false;
            for s in list.iter_mut() {
                if s.by.as_deref() == Some(from) {
                    // Owned: the task keeps the id of the branch its runs report to.
                    s.by = Some(to.to_string());
                    moved = true;
                }
            }
            (moved, moved)
        })
    }

    /// A new task in the place of one of the same name scheduled by the same conversation (`by`),
    /// or added: what it is now.
    pub(crate) fn put_task(&self, s: Schedule) -> Schedule {
        self.schedules.change(|list| {
            match list
                .iter_mut()
                .find(|x| x.name == s.name && x.by == s.by && s.by.is_some())
            {
                Some(x) => {
                    // The same id: its runs stay its history; paused by the user, or not put
                    // away, it stays so.
                    let id = std::mem::take(&mut x.id);
                    *x = Schedule {
                        id,
                        paused: x.paused,
                        settle: x.settle,
                        ..s
                    };
                    // Cloned: the list and the answer each keep it.
                    (true, x.clone())
                }
                None => {
                    // Cloned: as above.
                    list.push(s.clone());
                    (true, s)
                }
            }
        })
    }
}

impl Engine {
    /// The scheduled tasks, in the order they were made.
    pub fn schedules(&self) -> Vec<Schedule> {
        self.inner.schedules.get()
    }

    /// A new task, set up from conversation `from` (its folders, model and mode; none: those of
    /// a new conversation), every day at 9:00, waiting for its instruction: it runs once it has
    /// one. Its name is new among the tasks.
    pub fn new_schedule(&self, from: Option<&str>) -> Schedule {
        let now = now_ms();
        // The default words, in the interface's language: the field shows them.
        let words = said::schedule_default_when();
        let mut s = self.task_from(from, said::schedule_default_name(), now);
        // INVARIANT: the default words read (`when::read` reads both, tested).
        if set_when(&mut s, words, now, &cadence::System).is_err() {
            tracing::error!("the default time of a scheduled task does not read");
        }
        let s = self.inner.put_task(s);
        self.inner.emit_schedules();
        s
    }

    /// `/schedule` words (`/schedule chaque jour à 9h 10 fois trie les issues`): a task set up
    /// from conversation `from`, named by its instruction's first words. Err: why not, in the
    /// interface's words.
    pub fn schedule_words(&self, from: Option<&str>, words: &str) -> Result<Schedule, String> {
        let now = now_ms();
        let zone = cadence::System;
        let Some((w, head, text)) = when::read(words, now, &zone) else {
            // Owned: the answer travels to the interface.
            return Err(said::schedule_bad_when().to_string());
        };
        if text.trim().is_empty() {
            // Owned: as above.
            return Err(said::schedule_no_text().to_string());
        }
        // Sent again to this engine (its first host went before it answered): the task it made
        // a moment ago, never a second one.
        let folders = match from {
            Some(id) => self
                .inner
                .convs
                .lock()
                .get(id)
                // Cloned: compared below, past the list's lock.
                .map(|m| m.folders.clone())
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let made = self.inner.schedules.get().into_iter().find(|s| {
            s.by.is_none()
                && s.text == text
                && s.when == head
                && s.folders == folders
                && made_at(&s.id).is_some_and(|at| now - at < AGAIN_MS)
        });
        if let Some(s) = made {
            return Ok(s);
        }
        // Owned: the name, the instruction's first words.
        let name: String = text.chars().take(60).collect();
        let mut s = self.task_from(from, &name, now);
        take_when(&mut s, w, head, now, &zone).map_err(|why| said::refused(&why).to_string())?;
        s.text = text;
        let s = self.inner.put_task(s);
        self.inner.emit_schedules();
        Ok(s)
    }

    /// A task named `name` (made new among the tasks) set up from conversation `from`.
    fn task_from(&self, from: Option<&str>, name: &str, now: i64) -> Schedule {
        let (folders, pick, mode) = from
            .and_then(|id| {
                self.inner
                    .convs
                    .lock()
                    .get(id)
                    // Cloned: the task keeps the conversation's folders and pick.
                    .map(|m| (m.folders.clone(), m.pick.clone(), m.mode))
            })
            .unwrap_or_default();
        let name = free_name(name, &self.inner.schedules.list.lock());
        Schedule {
            id: crate::conversations::new_id(),
            name,
            when: String::new(),
            every: Every::Minutes(60 * 24),
            text: String::new(),
            folders,
            pick,
            mode,
            left: None,
            until: None,
            next: Some(now + 60 * 24 * 60_000),
            paused: false,
            settle: true,
            by: None,
            late: false,
        }
    }

    /// Changes task `id`: None, or why the change is not taken (a time that does not read), in
    /// the interface's words; the task is left as it was then.
    pub fn edit_schedule(&self, id: &str, edit: Edit) -> Option<String> {
        let now = now_ms();
        let said = self.inner.schedules.change(|list| {
            let Some(s) = list.iter_mut().find(|s| s.id == id) else {
                return (false, None);
            };
            // Copied: the task as it was, to see whether the edit changed it.
            let was = s.clone();
            let refused = match edit {
                Edit::Name(name) if !name.trim().is_empty() => {
                    // Owned: the task keeps it.
                    s.name = name.trim().to_string();
                    None
                }
                Edit::Name(_) => None,
                Edit::Text(text) => {
                    s.text = text;
                    None
                }
                Edit::When(words) => set_when(s, &words, now, &cadence::System).err(),
                Edit::Folders(folders) => {
                    s.folders = folders;
                    None
                }
                Edit::Pick(pick) => {
                    s.pick = pick;
                    None
                }
                Edit::Mode(mode) => {
                    s.mode = mode;
                    None
                }
                Edit::Settle(on) => {
                    s.settle = on;
                    None
                }
                Edit::Paused(true) => {
                    s.paused = true;
                    None
                }
                Edit::Paused(false) => {
                    s.paused = false;
                    None
                }
            };
            // Made to run again (its instruction written, resumed) past its time: from now on,
            // what was missed meanwhile is not caught up.
            if s.runs() && !was.runs() && s.next.is_some_and(|n| n <= now) {
                s.next = cadence::next(&s.every, now, &cadence::System)
                    .filter(|n| s.until.is_none_or(|u| *n <= u));
            }
            (
                *s != was,
                refused.map(|why| said::refused(&why).to_string()),
            )
        });
        self.inner.emit_schedules();
        said
    }

    /// Removes task `id`: where it stood and what it was, for an undo. Its runs stay.
    pub fn remove_schedule(&self, id: &str) -> Option<(usize, Schedule)> {
        let gone = self
            .inner
            .schedules
            .change(|list| match list.iter().position(|s| s.id == id) {
                Some(at) => (true, Some((at, list.remove(at)))),
                None => (false, None),
            });
        if gone.is_some() {
            self.inner.emit_schedules();
        }
        gone
    }

    /// Puts back a task removed (an undo) at its place, its next run as it was or, past, the
    /// next one from now; nothing when it is there already.
    pub fn put_schedule(&self, at: usize, mut s: Schedule) {
        let now = now_ms();
        if s.next.is_some_and(|n| n <= now) {
            s.next = cadence::after(&s.every, s.next.unwrap_or(now), now, &cadence::System)
                .filter(|n| s.until.is_none_or(|u| *n <= u));
        }
        s.late = false;
        self.inner.schedules.change(|list| {
            if list.iter().any(|x| x.id == s.id) {
                return (false, ());
            }
            let at = at.min(list.len());
            list.insert(at, s);
            (true, ())
        });
        self.inner.emit_schedules();
    }

    /// Runs task `id` now, besides its times (its count and its next run stay as they are):
    /// the conversation it opened.
    pub fn run_schedule(&self, id: &str) -> Option<crate::conversations::Meta> {
        // Its owner read and its run started as one step against a branch taking it over.
        let running = self.inner.schedules.running.lock();
        let s = self
            .inner
            .schedules
            .get()
            .into_iter()
            .find(|s| s.id == id)?;
        if s.text.trim().is_empty() {
            return None;
        }
        let conv = match self.inner.start_run(&s, now_ms()) {
            Ok(conv) => conv?,
            Err(why) => {
                self.inner.run_refused(&s, &why);
                return None;
            }
        };
        drop(running);
        // Copied: the run's meta, for its title where it is said.
        self.inner.convs.lock().get(&conv).cloned()
    }
}

/// What `/schedule` words would set, read now in the machine's local time: the task's name and
/// when it runs in the interface's words; Err: why not, in the interface's words. An interface
/// that hands the words on without an answer says it at once (the terminal).
pub fn preview(words: &str) -> Result<(String, String), &'static str> {
    let now = now_ms();
    let zone = cadence::System;
    let (w, head, text) = when::read(words, now, &zone).ok_or(said::schedule_bad_when())?;
    if text.trim().is_empty() {
        return Err(said::schedule_no_text());
    }
    let mut s = Schedule {
        id: String::new(),
        // Allocated: the name, the instruction's first words.
        name: text.chars().take(60).collect(),
        when: String::new(),
        every: Every::Minutes(60),
        text,
        folders: Vec::new(),
        pick: None,
        mode: None,
        left: None,
        until: None,
        next: None,
        paused: false,
        settle: true,
        by: None,
        late: false,
    };
    take_when(&mut s, w, head, now, &zone).map_err(|why| said::refused(&why))?;
    let when = said::every(&s);
    Ok((s.name, when))
}

/// When the soonest task of `list` runs: those that run, but those whose conversation that
/// scheduled them is not `live` (gone, or in the trash: they run again once it is back).
fn soonest_run(list: &[Schedule], live: impl Fn(&str) -> bool) -> Option<i64> {
    list.iter()
        .filter(|s| s.runs())
        .filter(|s| s.by.as_deref().is_none_or(&live))
        .filter_map(|s| s.next)
        .min()
}

/// `base`, or `base` numbered when a task of `taken` has it already.
fn free_name(base: &str, taken: &[Schedule]) -> String {
    let free = |name: &str| !taken.iter().any(|s| s.name == name);
    if free(base) {
        // Owned: the task keeps it.
        return base.to_string();
    }
    (2..)
        // Allocated: each name tried, a few at most.
        .map(|n| format!("{base} {n}"))
        .find(|name| free(name))
        .unwrap_or_else(|| base.to_string())
}

/// Whose task `s` is, read in the list of conversations `list`: the user's; a conversation's,
/// by its title (`untitled` for one without); or one in the trash or gone, and the task waits.
pub fn owner_of<'a>(
    s: &Schedule,
    list: &'a [crate::conversations::Meta],
    untitled: &'a str,
) -> said::Owner<'a> {
    let Some(by) = s.by.as_deref() else {
        return said::Owner::User;
    };
    match list.iter().find(|m| m.id == by && m.trashed.is_none()) {
        Some(m) if m.title.is_empty() => said::Owner::Chat(untitled),
        Some(m) => said::Owner::Chat(&m.title),
        None => said::Owner::Gone,
    }
}

/// Task `id`'s runs in `list`, the newest first.
pub fn runs_of<'a>(
    list: &'a [crate::conversations::Meta],
    id: &str,
) -> Vec<&'a crate::conversations::Meta> {
    // Borrowed: the list's own metas, sorted once per call.
    let mut runs: Vec<&crate::conversations::Meta> = list
        .iter()
        .filter(|m| m.trashed.is_none() && m.run.as_ref().is_some_and(|r| r.of == id))
        .collect();
    runs.sort_by_key(|m| std::cmp::Reverse(m.run.as_ref().map_or(0, |r| r.at)));
    runs
}
