use std::sync::Arc;

use alpaa_core::{BoxFuture, Job, JobControl, JobKind};
use parking_lot::Mutex;

use super::*;
use crate::Options;
use crate::config::Paths;

/// What a fake CLI process was asked to do, and how many times its outputs were read.
#[derive(Default)]
struct Asked(Mutex<Vec<String>>);

impl JobControl for Asked {
    fn stop(&self, id: &str) {
        self.0.lock().push(format!("stop {id}"));
    }

    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>> {
        let mut asked = self.0.lock();
        asked.push(format!("read {id}"));
        let out = format!("out of {id}, read {}", asked.len());
        Box::pin(async move { Some(out) })
    }
}

fn job(id: &str, kind: JobKind) -> Job {
    Job {
        id: id.into(),
        kind,
        what: format!("npm run {id}"),
        since: 1_000,
        agent: None,
    }
}

/// Two processes of one conversation hold work under the same CLI id: the conversation shows
/// both, each named apart; a stop goes to the process that holds the job, "stop all" to every
/// one; an output is read from the one that holds it, answered at once with the last read after
/// the first; a process left with nothing leaves the set.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_conversations_background_work_is_told_stopped_and_read_by_its_process() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let (a, b) = (Arc::new(Asked::default()), Arc::new(Asked::default()));
    let inner = &engine.inner;
    inner.jobs_told("c", 1, vec![job("dev", JobKind::Command)], a.clone());
    inner.jobs_told("c", 2, vec![job("dev", JobKind::Monitor)], b.clone());
    let ids: Vec<String> = engine.jobs("c").into_iter().map(|j| j.id).collect();
    assert_eq!(ids, ["1:dev", "2:dev"]);
    assert_eq!(engine.jobs("other"), []);

    engine.stop_jobs("c", Some("2:dev"));
    assert!(a.0.lock().is_empty());
    assert_eq!(*b.0.lock(), ["stop dev"]);
    engine.stop_jobs("c", Some("dev"));
    engine.stop_jobs("c", None);
    assert_eq!(*a.0.lock(), ["stop dev"]);

    let first = engine.job_output("c", "1:dev").await;
    assert_eq!(first.as_deref(), Some("out of dev, read 2"));
    // Answered at once with that read while the next one runs.
    assert_eq!(engine.job_output("c", "1:dev").await, first);
    assert_eq!(engine.job_output("c", "1:gone").await, None);

    inner.jobs_told("c", 1, Vec::new(), a.clone());
    let ids: Vec<String> = engine.jobs("c").into_iter().map(|j| j.id).collect();
    assert_eq!(ids, ["2:dev"]);
    inner.jobs_told("c", 2, Vec::new(), b);
    assert!(
        inner.jobs.held.lock().is_empty() && inner.jobs.outputs.lock().is_empty(),
        "nothing kept once nothing runs"
    );
}

/// The line near the composer: one job by what it does, more counted by their kind, or as jobs
/// when their kinds differ; how long one ran, to the minute, then in days; the end of an output.
#[test]
fn the_line_says_one_job_whole_and_counts_more() {
    crate::lang::set(crate::lang::Lang::En);
    assert_eq!(line(&[]), "");
    assert_eq!(
        line(&[job("dev", JobKind::Command)]),
        "Command in the background: npm run dev"
    );
    let two = [job("a", JobKind::Command), job("b", JobKind::Command)];
    assert_eq!(line(&two), "2 commands in the background");
    let mixed = [job("a", JobKind::Command), job("b", JobKind::Agent)];
    assert_eq!(line(&mixed), "2 jobs in the background");
    assert_eq!(ran(0, 59_000), "just started");
    assert_eq!(ran(0, 125_000), "for 2 min");
    assert_eq!(ran(0, 3_900_000), "for 1 h 05");
    assert_eq!(ran(0, 3 * 86_400_000 + 7_300_000), "for 3 d 2 h");
    assert_eq!(next_change(0, 125_000), 180_000);
    assert_eq!(
        tail("\n\n  \nVITE ready\n\nLocal: x\n\n", 8),
        "VITE ready\n\nLocal: x"
    );
    assert_eq!(tail("a\nb\nc\nd", 2), "c\nd");
    // The next turn reads, after the view, what still runs, a job a line; nothing when none does.
    assert_eq!(still_running(&[]), None);
    let told = still_running(&[job("dev", JobKind::Command), job("w", JobKind::Monitor)]);
    assert!(
        told.as_deref()
            .is_some_and(|t| t.ends_with("\n- command: npm run dev\n- watch: npm run w\n\n")),
        "{told:?}"
    );
    for (name, fr, en) in said::WORDS {
        let holes = |s: &'static str| -> Vec<&'static str> {
            s.split('{')
                .skip(1)
                .filter_map(|p| p.split('}').next())
                .collect()
        };
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
