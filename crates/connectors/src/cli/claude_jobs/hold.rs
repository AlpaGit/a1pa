//! A turn's process held while its background work runs (see the head of `claude_jobs`).

use std::sync::Arc;

use alpaa_core::{JobControl, Mode, ToolHost};
use serde_json::Value;
use tokio::io::{BufReader, Lines};
use tokio::process::{Child, ChildStdout};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::report::{report, tail_of};
use super::{Control, GRACE, Jobs, LOOK, now_ms};
use crate::cli::asking::Asking;
use crate::cli::claude_ask::{self, on_control};
use crate::cli::process::DRAIN;

/// What keeps a held process going: its output, its input's writer, and where its work is told.
pub(crate) struct Held {
    pub child: Child,
    pub lines: Lines<BufReader<ChildStdout>>,
    pub writing: JoinHandle<()>,
    pub jobs: Jobs,
    /// Its subagents, followed after the turn as during it.
    pub subagents: crate::cli::claude_subagents::Subagents,
    pub control: Arc<Control>,
    pub tools: Arc<dyn ToolHost>,
    /// The mode the session runs in: what its subagents' requests are answered by.
    pub mode: Option<Mode>,
    /// The call's own folder (its prompt, its hook's): it goes with the process.
    pub scratch: crate::cli::Scratch,
}

/// Keeps a turn's process while its background work runs (see the module's head), off the call.
pub(crate) fn hold(mut held: Held) {
    // Kept with the work, past the call: a departure does not wait for it.
    held.scratch.outlives();
    tokio::spawn(async move {
        let Held {
            mut child,
            mut lines,
            writing,
            mut jobs,
            mut subagents,
            control,
            tools,
            mode,
            scratch,
        } = held;
        jobs.holding = true;
        let mut asking: Asking<claude_ask::Tag> = Asking::new();
        // The reports on their way, each posted once the end of its output is read: the process
        // stays until they are out (a read may need it).
        let mut reports: Vec<JoinHandle<()>> = Vec::new();
        // A turn of Claude Code's own is under way, and was interrupted.
        let mut interrupted = false;
        // Since when nothing runs while a job gone from the set has not said how it ended.
        let mut grace: Option<Instant> = None;
        let mut exited = false;
        // When the process was seen gone: its output then has `DRAIN` to end. A command of its
        // work left running may hold that output open, and must never keep this task, its
        // input's writer and its folder for as long as it runs.
        let mut reaped: Option<Instant> = None;
        loop {
            for e in std::mem::take(&mut jobs.ended) {
                // Shared with the report's task: the control reads the output when no file
                // has it, the host takes the report.
                let (control, tools) = (Arc::clone(&control), Arc::clone(&tools));
                reports.push(tokio::spawn(async move {
                    let tail = tail_of(&e, &control).await;
                    tools.job_ended(report(&e, tail.as_deref()));
                }));
            }
            reports.retain(|r| !r.is_finished());
            if let Some(live) = jobs.take_changed() {
                let shared: Arc<dyn JobControl> = Arc::<Control>::clone(&control);
                tools.jobs(control.source, live, shared);
            }
            if exited {
                break;
            }
            let idle = jobs.live().is_empty();
            if idle {
                // Completion can precede the last stream counters and result too. Give those
                // lines the same grace as a notification that follows the live set's removal.
                let waited = match grace {
                    Some(at) => at.elapsed() >= GRACE,
                    None => {
                        grace = Some(Instant::now());
                        false
                    }
                };
                if waited && reports.is_empty() && !asking.waiting() {
                    // Finish the process, then drain stdout to EOF: a ready wait() must not
                    // discard buffered deltas or the final cumulative usage snapshot.
                    if reaped.is_none() {
                        crate::platform::adopt(&child).await;
                        let _ = child.start_kill();
                        let _ = child.wait().await;
                        reaped = Some(Instant::now());
                    }
                }
            } else {
                grace = None;
            }
            let drained = reaped.map_or_else(Instant::now, |at| at + DRAIN);
            let line = tokio::select! {
                l = lines.next_line() => l,
                _ = child.wait(), if reaped.is_none() => {
                    reaped = Some(Instant::now());
                    continue;
                }
                _ = tokio::time::sleep_until(drained), if reaped.is_some() => {
                    exited = true;
                    jobs.cut();
                    continue;
                }
                Some((id, tag, decision)) = asking.next(), if asking.busy() => {
                    let _ = control.input.send(claude_ask::answer(&id, &tag, decision));
                    continue;
                }
                _ = tokio::time::sleep(LOOK), if idle && reaped.is_none() => continue,
            };
            let Ok(Some(line)) = line else {
                exited = true;
                jobs.cut();
                continue;
            };
            if control.answered(&line) {
                continue;
            }
            // What its subagents ask goes to the conversation, as during a turn.
            if let Some(asked) = claude_ask::control(&line) {
                on_control(asked, Some(&tools), mode, &mut asking, &control.input);
                continue;
            }
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // A subagent's own messages: its thread, not a turn.
            if let Some(parent) = msg["parent_tool_use_id"].as_str() {
                subagents.own(parent, &msg);
                for told in subagents.take() {
                    tools.subagent(told);
                }
                continue;
            }
            match msg["type"].as_str().unwrap_or_default() {
                "user" => {
                    if let Some(report) = jobs.observation(&msg) {
                        tools.job_ended(report);
                    }
                }
                "system" => {
                    jobs.read(&msg, now_ms());
                    jobs.end_left_over(child.id());
                    subagents.system(&msg);
                    jobs.tie(|task| subagents.call_of(task));
                    for told in subagents.take() {
                        tools.subagent(told);
                    }
                }
                // A turn of its own began: nobody would see it, so it stops at once.
                "stream_event" | "assistant" => {
                    if let Some(usage) = subagents.usage.own("", &msg) {
                        tools.subagent(usage);
                    }
                    if !interrupted {
                        control.interrupt();
                        interrupted = true;
                    }
                }
                "result" => {
                    subagents.usage.result(&msg);
                    interrupted = false;
                }
                _ => {}
            }
        }
        // Itself alone: what a command of its work left running lives on, and dies with the app
        // (`platform::adopt`, while it is still below the process).
        if reaped.is_none() {
            crate::platform::adopt(&child).await;
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
        writing.abort();
        drop(scratch);
        // Gone: the subagents still running with it.
        subagents.cut();
        for told in subagents.take() {
            tools.subagent(told);
        }
        // Gone: its work with it (a report still on its way reads its output's file, or comes
        // without its end).
        let source = control.source;
        tools.jobs(source, Vec::new(), control);
    });
}
