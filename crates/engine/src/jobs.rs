//! The work a conversation's coding agent runs in the background (docs/CONNECTORS.md §6.15): a
//! command left running, a watch, a subagent of the CLI's own, as the CLI tells it during a turn
//! and after it while its process holds that work (`ToolHost::jobs`). Kept in RAM only: it lives
//! as long as the CLI's process, which dies with the app. The commands left to a1pa itself, which
//! outlive it, are told here too (`longrun`). Every front end shows it near the
//! composer, with the end of each output and a stop (`Engine::stop_jobs`); what ended by itself
//! after its turn reaches the agent as a report (`ToolHost::job_ended`, through the mail of
//! `subchats`), which opens a turn.

use std::collections::HashMap;
use std::sync::Arc;

use alpaa_core::{Job, JobControl, JobKind};
use parking_lot::Mutex;

use crate::events::EngineEvent;
use crate::{Engine, Inner};

/// One CLI process's work, and how to act on it.
struct Held {
    source: u64,
    jobs: Vec<Job>,
    control: Arc<dyn JobControl>,
}

/// An output as last read for a front end: None, not read yet; Some(None), it can't be read.
type Read = Option<Option<String>>;

/// Every conversation's background work, by conversation, and the outputs the front ends look
/// at, by conversation and job (a front end reads one each second: it is answered at once with
/// the last read while the next runs, never kept waiting on the CLI).
#[derive(Default)]
pub(crate) struct Jobs {
    held: Mutex<HashMap<String, Vec<Held>>>,
    outputs: Mutex<HashMap<(String, String), (Read, bool)>>,
}

/// A job's id as the front ends know it: its process's number, then the CLI's id, unique only in
/// its process. Allocated: once per job told.
fn shown_id(source: u64, id: &str) -> String {
    format!("{source}:{id}")
}

/// The process and the CLI's id a front end's job id names.
fn parse_id(job: &str) -> Option<(u64, &str)> {
    let (source, id) = job.split_once(':')?;
    Some((source.parse().ok()?, id))
}

impl Jobs {
    /// What conversation `id` runs in the background, every process's, in the order told.
    pub(crate) fn of(&self, id: &str) -> Vec<Job> {
        // Cloned: what a front end is told, a few short strings a job, its id made unique.
        self.held
            .lock()
            .get(id)
            .map(|held| {
                held.iter()
                    .flat_map(|h| {
                        h.jobs.iter().map(|j| Job {
                            id: shown_id(h.source, &j.id),
                            ..j.clone()
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What conversation `id`'s agent left running, without the commands the user runs
    /// (`bang`): what a turn is told of.
    pub(crate) fn left_by_agent(&self, id: &str) -> Vec<Job> {
        // Cloned: what a turn is told of, a few short strings a job, once per turn.
        self.held
            .lock()
            .get(id)
            .map(|held| {
                held.iter()
                    .filter(|h| h.source != crate::bang::SOURCE)
                    .flat_map(|h| {
                        h.jobs.iter().map(|j| match h.source {
                            // Its agent reads it and stops it by its id (`background_runs`).
                            crate::longrun::SOURCE => Job {
                                what: format!("{} ({})", j.what, j.id),
                                ..j.clone()
                            },
                            _ => j.clone(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Process `source` of conversation `id` holds `jobs` now; what the conversation runs.
    fn set(&self, id: &str, source: u64, jobs: Vec<Job>, control: Arc<dyn JobControl>) {
        // An output read for a job gone from this process goes with it.
        self.outputs.lock().retain(|(conv, job), _| {
            conv != id
                || parse_id(job).is_none_or(|(s, j)| s != source || jobs.iter().any(|x| x.id == j))
        });
        let mut all = self.held.lock();
        // Owned: kept by conversation as long as it runs work.
        let held = all.entry(id.to_string()).or_default();
        held.retain(|h| h.source != source);
        if !jobs.is_empty() {
            held.push(Held {
                source,
                jobs,
                control,
            });
        }
        if held.is_empty() {
            all.remove(id);
        }
    }

    /// The controls of conversation `id`'s work, with each one's process number and the CLI's
    /// ids it holds.
    fn controls(&self, id: &str) -> Vec<(Arc<dyn JobControl>, u64, Vec<String>)> {
        self.held
            .lock()
            .get(id)
            .map(|held| {
                held.iter()
                    .map(|h| {
                        // Shared: acted on past the lock; the ids, a few bytes each.
                        let ids = h.jobs.iter().map(|j| j.id.clone()).collect();
                        (Arc::clone(&h.control), h.source, ids)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Everything that runs in the background, with its conversation, and whether it goes on
    /// without a1pa (`moving`).
    pub(crate) fn all(&self) -> Vec<(String, Job, bool)> {
        // Cloned: said past the lock, a few short strings a job, once per look.
        self.held
            .lock()
            .iter()
            .flat_map(|(id, held)| {
                held.iter()
                    .flat_map(|h| {
                        h.jobs
                            .iter()
                            .map(|j| (j, h.source == crate::longrun::SOURCE))
                    })
                    .map(|(j, goes_on)| (id.clone(), j.clone(), goes_on))
            })
            .collect()
    }

    /// How many conversations run work in the background.
    pub(crate) fn any(&self) -> usize {
        self.held.lock().len()
    }

    /// Whether conversation `id` runs work in the background.
    pub(crate) fn runs(&self, id: &str) -> bool {
        self.held.lock().contains_key(id)
    }
}

impl Inner {
    /// Conversation `id`'s CLI process `source` holds `jobs` now (`ToolHost::jobs`).
    pub(crate) fn jobs_told(
        &self,
        id: &str,
        source: u64,
        jobs: Vec<Job>,
        control: Arc<dyn JobControl>,
    ) {
        self.jobs.set(id, source, jobs, control);
        self.emit(EngineEvent::Jobs {
            // Owned: the event travels to every front end.
            id: id.to_string(),
            jobs: self.jobs.of(id),
        });
    }
}

impl Engine {
    /// What conversation `id` runs in the background now.
    pub fn jobs(&self, id: &str) -> Vec<Job> {
        self.inner.jobs.of(id)
    }

    /// Stops job `job` of conversation `id`, or every one when None. The CLI then tells it
    /// ended: it leaves the list then, never before (it may take a moment to stop).
    pub fn stop_jobs(&self, id: &str, job: Option<&str>) {
        let named = job.map(parse_id);
        for (control, source, ids) in self.inner.jobs.controls(id) {
            for j in &ids {
                let this = match named {
                    None => true,
                    Some(Some((s, x))) => s == source && x == j,
                    Some(None) => false,
                };
                if this {
                    control.stop(j);
                }
            }
        }
    }

    /// The end of job `job`'s output in conversation `id` (its id as `jobs` tells it), as its
    /// CLI keeps it. None: none kept, or the job is gone. The first read waits for the CLI (a few
    /// milliseconds, 5 s at most); after it, the last read is answered at once while the next one
    /// runs: a front end that reads each second never waits on it, nor makes wait what it sends
    /// after.
    pub fn job_output(
        &self,
        id: &str,
        job: &str,
    ) -> impl std::future::Future<Output = Option<String>> + Send + 'static {
        let named = parse_id(job);
        let control = named.and_then(|(source, raw)| {
            self.inner
                .jobs
                .controls(id)
                .into_iter()
                .find(|(_, s, ids)| *s == source && ids.iter().any(|j| j == raw))
                .map(|(c, _, _)| c)
        });
        // Owned: the key and the CLI's id outlive the borrow, as the read does.
        let key = (id.to_string(), job.to_string());
        let raw = named.map(|(_, j)| j.to_string());
        let (last, reading) = {
            let mut outputs = self.inner.jobs.outputs.lock();
            // Copied: the key stays with the read, which keeps its answer under it.
            let entry = outputs.entry(key.clone()).or_insert((None, false));
            let reading = std::mem::replace(&mut entry.1, true);
            // Cloned: the last read, answered while the next runs (a few kilobytes).
            (entry.0.clone(), reading)
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        if !reading {
            // Shared with the read, which keeps its answer for the next ask; on the engine's
            // runtime, where the read waits on the CLI with its timers.
            let inner = Arc::clone(&self.inner);
            self.inner.rt.spawn(async move {
                let out = match (control, raw) {
                    (Some(c), Some(raw)) => c.output(&raw).await,
                    _ => None,
                };
                if let Some(entry) = inner.jobs.outputs.lock().get_mut(&key) {
                    // Cloned: kept for the next ask, and answered to this one.
                    *entry = (Some(out.clone()), false);
                }
                let _ = tx.send(out);
            });
        }
        async move {
            match last {
                Some(out) => out,
                None if !reading => rx.await.ok().flatten(),
                // A first read on its way for another front end: its answer comes on the next ask.
                None => None,
            }
        }
    }
}

/// How long a job has run, in the interface's words, to the minute ("depuis 3 min", "depuis
/// 1 h 05"): it is redrawn once a minute at most. From `since` (ms since the epoch) to `now`.
/// Allocated: a few characters, made when the text changes.
pub fn ran(since: i64, now: i64) -> String {
    let m = (now - since).max(0) / 60_000;
    let time = match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, 0) => return said::since_moment().to_string(),
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m:02}"),
        (d, 0, _) => format!("{d} {}", said::day()),
        (d, h, _) => format!("{d} {} {h} h", said::day()),
    };
    said::since().replace("{time}", &time)
}

/// When `ran` says something else for a job begun at `since`, from `now`: at its next minute.
pub fn next_change(since: i64, now: i64) -> i64 {
    now + 60_000 - (now - since).max(0) % 60_000
}

/// The end of an output as the front ends show it: its last `lines` lines, without the blank
/// ones they begin with nor its trailing blanks; a borrow of it.
pub fn tail(out: &str, lines: usize) -> &str {
    let out = out.trim_end();
    let mut from = 0;
    let mut seen = 0;
    for (k, c) in out.char_indices().rev() {
        if c == '\n' {
            seen += 1;
            if seen == lines {
                from = k + 1;
                break;
            }
        }
    }
    let mut end = &out[from..];
    while let Some(k) = end.find('\n') {
        if !end[..k].trim().is_empty() {
            break;
        }
        end = &end[k + 1..];
    }
    end
}

/// What a turn reads after the view while work an earlier turn left in the background still
/// runs (decision of the user, 2026-11-11): only then, a job a line, in English as every prompt;
/// its end comes as a report (`ToolHost::job_ended`). None: nothing runs.
pub(crate) fn still_running(jobs: &[Job]) -> Option<String> {
    use std::fmt::Write as _;
    if jobs.is_empty() {
        return None;
    }
    // Allocated: the block, owned by the call (a line a job, once per turn while work runs).
    let mut out = String::from(
        "Still running in the background, left by an earlier turn (each one's end reaches you \
         as a message starting \"[Background]\"):\n",
    );
    for j in jobs {
        let kind = match j.kind {
            JobKind::Command => "command",
            JobKind::Monitor => "watch",
            JobKind::Agent => "subagent",
            JobKind::Other => "work",
        };
        let what = j.what.lines().next().unwrap_or_default();
        // Writing into a String cannot fail.
        let _ = writeln!(out, "- {kind}: {what}");
    }
    out.push('\n');
    Some(out)
}

/// The line near the composer: one job by what it does, more counted ("2 commandes en
/// arrière-plan"). Empty: none.
pub fn line(jobs: &[Job]) -> String {
    match jobs {
        [] => String::new(),
        [one] => said::one_job()
            .replace("{kind}", kind(one.kind))
            .replace("{what}", &one.what),
        many => {
            let same = many.iter().all(|j| j.kind == many[0].kind);
            let n = many.len().to_string();
            match (same, many[0].kind) {
                (true, JobKind::Command) => said::commands_many().replace("{n}", &n),
                (true, JobKind::Monitor) => said::monitors_many().replace("{n}", &n),
                (true, JobKind::Agent) => said::agents_many().replace("{n}", &n),
                _ => said::jobs_many().replace("{n}", &n),
            }
        }
    }
}

/// A kind of work, in the interface's words.
pub fn kind(k: JobKind) -> &'static str {
    match k {
        JobKind::Command => said::kind_command(),
        JobKind::Monitor => said::kind_monitor(),
        JobKind::Agent => said::kind_agent(),
        JobKind::Other => said::kind_other(),
    }
}

pub mod said {
    /// The texts of the background work, as functions in the interface's language, and the same
    /// table by name for the phone's page (`phone::web`).
    macro_rules! words {
        ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
            $(
                $(#[$meta])*
                pub fn $name() -> &'static str {
                    match crate::lang::current() {
                        crate::lang::Lang::Fr => $fr,
                        crate::lang::Lang::En => $en,
                    }
                }
            )*

            /// Every text by name, in French and in English.
            pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
        };
    }

    words! {
        /// The line near the composer, for one job: its kind, then what it does.
        one_job { fr: "{kind} en arrière-plan : {what}", en: "{kind} in the background: {what}" }
        commands_many { fr: "{n} commandes en arrière-plan", en: "{n} commands in the background" }
        monitors_many { fr: "{n} surveillances en arrière-plan", en: "{n} watches in the background" }
        agents_many { fr: "{n} sous-agents en arrière-plan", en: "{n} subagents in the background" }
        jobs_many { fr: "{n} travaux en arrière-plan", en: "{n} jobs in the background" }
        kind_command { fr: "Commande", en: "Command" }
        kind_monitor { fr: "Surveillance", en: "Watch" }
        kind_agent { fr: "Sous-agent", en: "Subagent" }
        kind_other { fr: "Travail", en: "Work" }
        /// The counted line's toggle, the rows' actions, and what a row says.
        list_open { fr: "Afficher la liste", en: "Show the list" }
        list_close { fr: "Masquer la liste", en: "Hide the list" }
        stop { fr: "Arrêter", en: "Stop" }
        output { fr: "Sortie", en: "Output" }
        output_close { fr: "Masquer la sortie", en: "Hide the output" }
        /// The palettes' entries for the work of the conversation shown.
        entry_output { fr: "Sortie : {what}", en: "Output: {what}" }
        entry_stop { fr: "Arrêter : {what}", en: "Stop: {what}" }
        entry_stop_all { fr: "Tout arrêter en arrière-plan", en: "Stop all background work" }
        stop_all { fr: "Tout arrêter", en: "Stop all" }
        since { fr: "depuis {time}", en: "for {time}" }
        since_moment { fr: "depuis un instant", en: "just started" }
        /// A day, after its count ("depuis 3 j 2 h").
        day { fr: "j", en: "d" }
        no_output { fr: "Rien d'écrit pour l'instant.", en: "Nothing written yet." }
        output_gone { fr: "Sa sortie ne se lit pas.", en: "Its output can't be read." }
        reading { fr: "Lecture de la sortie…", en: "Reading the output…" }
    }
}

#[cfg(test)]
mod tests;
