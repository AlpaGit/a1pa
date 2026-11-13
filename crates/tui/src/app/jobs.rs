//! The work the shown conversation's coding agent runs in the background
//! (`alpaa_engine::jobs`): one quiet line each in the dock (three at most, more counted), its
//! palette entries ("Output: …" opens the end of what it writes just above its line, read again
//! each second while it shows; "Stop: …"; "Stop all" for more than one).

use std::time::{Duration, Instant};

use alpaa_core::Job;
use alpaa_engine::jobs::said;

use super::App;
use super::overlay::Entry;
use crate::port::Port;

/// How often an output that shows is read again.
const READ_EVERY: Duration = Duration::from_secs(1);

/// What a palette entry does with the work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobAct {
    /// Opens, or closes, the output of this job.
    Output(String),
    /// Stops this job, or every one (None).
    Stop(Option<String>),
}

/// The job whose output shows, and what was read of it.
#[derive(Default)]
pub struct JobsState {
    /// The conversation and the job.
    pub open: Option<(String, String)>,
    /// Its output's end as last read: None, not read yet; Some(None), it can't be read.
    pub out: Option<Option<String>>,
    /// A read is on its way since then.
    asked: Option<Instant>,
    /// The last read came then.
    read_at: Option<Instant>,
}

impl<P: Port> App<P> {
    /// What the conversation shown runs in the background.
    pub fn jobs_shown(&self) -> &[Job] {
        self.current
            .as_deref()
            .and_then(|id| self.threads.get(id))
            .map(|t| t.jobs.as_slice())
            .unwrap_or_default()
    }

    /// The palette's entries for that work.
    pub(crate) fn job_entries(&self, out: &mut Vec<Entry>) {
        let jobs = self.jobs_shown();
        for j in jobs {
            let what = alpaa_engine::words::plain(&j.what);
            // Owned: each entry keeps the job it acts on and its words. A subagent's work shows in
            // its thread, not as an output: only its stop.
            if j.agent.is_none() {
                out.push(Entry::Job(
                    JobAct::Output(j.id.clone()),
                    said::entry_output().replace("{what}", &what),
                ));
            }
            out.push(Entry::Job(
                JobAct::Stop(Some(j.id.clone())),
                said::entry_stop().replace("{what}", &what),
            ));
        }
        if jobs.len() > 1 {
            out.push(Entry::Job(
                JobAct::Stop(None),
                said::entry_stop_all().to_string(),
            ));
        }
    }

    pub(crate) fn job_act(&mut self, act: JobAct) {
        let Some(id) = self.current.clone() else {
            return;
        };
        match act {
            JobAct::Stop(job) => self.port.stop_jobs(&id, job.as_deref()),
            JobAct::Output(job) => {
                let same = self
                    .jobs
                    .open
                    .as_ref()
                    .is_some_and(|(c, j)| *c == id && *j == job);
                self.jobs = JobsState::default();
                if !same {
                    self.jobs.open = Some((id, job));
                }
            }
        }
    }

    /// Each tick: the output that shows is read again when due; one whose job ended closes.
    pub(crate) fn tick_jobs(&mut self, now: Instant) {
        let Some((id, job)) = &self.jobs.open else {
            return;
        };
        let live = self
            .threads
            .get(id)
            .is_some_and(|t| t.jobs.iter().any(|j| j.id == *job));
        if !live || self.current.as_deref() != Some(id.as_str()) {
            self.jobs = JobsState::default();
            return;
        }
        let due = self.jobs.read_at.is_none_or(|at| now - at >= READ_EVERY);
        if due && self.jobs.asked.is_none() {
            self.port.job_output(id, job);
            self.jobs.asked = Some(now);
        }
    }

    /// A read of job `job`'s output came.
    pub(crate) fn job_output_came(&mut self, id: String, job: String, out: Option<String>) {
        if self.jobs.open.as_ref() != Some(&(id, job)) {
            return;
        }
        self.jobs.out = Some(out);
        self.jobs.asked = None;
        self.jobs.read_at = Some(self.now);
    }
}
