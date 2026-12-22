//! A call of the Anthropic account connector (`claude`): Claude Code started for it, its
//! `stream-json` read until the turn ends, Full access kept even when the CLI refuses it,
//! and the messages it did not take handed back.

use std::sync::Arc;

use alpaa_core::{Ask, Decision, End, Event, Mode, Stop, Work};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::account::Lane;
use super::asking::Asking;
use super::claude::Claude;
use super::claude_args;
use super::claude_ask::{self, control, on_control};
use super::claude_jobs;
use super::claude_session;
use super::claude_stream::{ClaudeStream, Outcome};
use super::process::{DRAIN, IDLE, ended_with, fatal, finish};
use crate::agent::send::fail;
use crate::agent::wire::{Halt, Live};
use crate::platform;
use crate::{classify, models};

mod start;
mod timing;

use start::Started;
use timing::Timing;

fn lost() -> End {
    End::failed(Stop::Lost, "Stopped.")
}

impl Claude {
    pub(super) async fn run(
        self: Arc<Self>,
        (ask, lane): (Ask, Lane),
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> End {
        let work = ask.tools.as_ref().and_then(|t| t.work());
        // Messages received but not yet handed to the CLI are returned at the end.
        let mut held: Vec<alpaa_core::Input> = Vec::new();
        let mut timing = Timing::new(&ask, &stop, lane.waiting());
        let mut end = self
            .go(
                (&ask, &lane, &mut timing),
                work.as_ref(),
                &events,
                (&mut inbox, &mut held),
                &stop,
            )
            .await;
        timing.finish(&end);
        if stop.is_cancelled() {
            end = lost();
        }
        // Those taken out first came first.
        end.left
            .extend(held.drain(..).filter_map(alpaa_core::Input::returned));
        inbox.close();
        while let Ok(say) = inbox.try_recv() {
            end.left.extend(say.returned());
        }
        end
    }

    /// One run of the call, in `work` (None: a chat). `inbox`: the messages handed
    /// to the call, and those taken out of it but not handed to the CLI yet.
    async fn go(
        &self,
        (ask, lane, timing): (&Ask, &Lane, &mut Timing<'_>),
        work: Option<&Work>,
        events: &UnboundedSender<Event>,
        (inbox, held): (
            &mut UnboundedReceiver<alpaa_core::Input>,
            &mut Vec<alpaa_core::Input>,
        ),
        stop: &CancellationToken,
    ) -> End {
        let Started {
            mut child,
            stdout,
            errors,
            input,
            writing,
            scratch,
            native,
            mcp,
            mut pass,
            room: _room,
        } = match self.start((ask, lane, timing), work, stop).await {
            Ok(started) => started,
            Err(end) => return end,
        };
        let mut stream = ClaudeStream::new(mcp.is_some(), Live::new(events.clone()));
        stream.subagents.usage.resumed = native.as_ref().is_some_and(|n| n.resume.is_some());
        // Shared: the engine stops a job or reads its output through it, from another task.
        let jobs = claude_jobs::Control::new(input.clone(), &stream.jobs);
        let mut told_jobs = false;
        let mut lines = BufReader::new(stdout).lines();
        let mut outcome: Option<Outcome> = None;
        let mut broken: Option<String> = None;
        let mut told_gate = false;
        // A request was declined by the user's message: the turn it stopped ends next, its
        // message going on after it whatever that end says.
        let mut answering = false;
        // Whether it said the session it runs on (it does first thing).
        let mut on_session = false;
        let mut asking: Asking<claude_ask::Tag> = Asking::new();
        // The permission mode asked of Claude Code's own tools. Python alone asks none: the CLI
        // runs `dontAsk` with a1pa's python tool only (`claude_args::python_only`), whose kernel
        // works in full access itself (docs/PYTHON.md); read as a refused full access, every
        // call of a conversation in folders ended there, and its turn retried for ever.
        let python = ask.tools.as_ref().is_some_and(|t| t.python_only());
        let asked = work.filter(|_| !python).map(|w| w.mode);
        // The mode the session runs in, once it said: what decides whether its prompts are
        // approved on their own.
        let mut took: Option<Mode> = None;
        // When the CLI exited: its output then has `DRAIN` to end (a child of it may hold it).
        let mut exited: Option<Instant> = None;
        let mut first_output = false;
        let mut first_text = false;
        loop {
            let until = exited.map_or_else(|| Instant::now() + IDLE, |at| at + DRAIN);
            // A CLI waiting on the user is not stuck, however long they take.
            let timed = exited.is_some() || !asking.waiting();
            let line = tokio::select! {
                l = lines.next_line() => l,
                _ = stop.cancelled() => break,
                _ = child.wait(), if exited.is_none() => {
                    exited = Some(Instant::now());
                    continue;
                }
                Some(say) = inbox.recv(), if stream.began && exited.is_none() && !answering => {
                    if matches!(&say, alpaa_core::Input::Pending(ticket) if !ticket.pending()) {
                        continue;
                    }
                    // Urgent tickets need a control interrupt: stream-json consumes user input
                    // only after result. Retain the ticket, still retractable, until that boundary.
                    let urgent = matches!(say, alpaa_core::Input::Pending(_));
                    held.push(say);
                    if urgent {
                        jobs.interrupt();
                        answering = true;
                    }
                    continue;
                }
                Some((id, tag, decision)) = asking.next(), if asking.busy() => {
                    let _ = input.send(claude_ask::answer(&id, &tag, decision));
                    if decision == Decision::Answered {
                        // Declined by the user's message (docs/CONNECTORS.md §6.3): its turn
                        // stops at once, and the message goes on in the same session as the
                        // user's next words, as Claude Code's own "tell Claude what to do
                        // differently" does. Seen live: the message told in the refusal alone
                        // was passed over, the action tried again.
                        if let Some(call) = claude_ask::tool_use(&tag) {
                            // Owned: the stream keeps the ids past the request.
                            stream.answered.insert(call.to_string());
                        }
                        held.extend(std::iter::from_fn(|| inbox.try_recv().ok()));
                        if !answering {
                            jobs.interrupt();
                            answering = true;
                        }
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(until), if timed => {
                    if exited.is_none() {
                        broken = Some(format!("Claude Code was silent for {} minutes.", IDLE.as_secs() / 60));
                    }
                    break;
                }
            };
            let line = match line {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(e) => {
                    broken = Some(format!("Could not read Claude Code: {e}"));
                    break;
                }
            };
            if line.trim().is_empty() || jobs.answered(&line) {
                continue;
            }
            if !first_output {
                first_output = true;
                timing.mark("first_stdout_line");
            }
            if let Some(control) = control(&line) {
                on_control(control, ask.tools.as_ref(), took, &mut asking, &input);
                continue;
            }
            let read = stream.line(&line);
            if !first_text
                && (stream.text_received
                    || read
                        .as_ref()
                        .ok()
                        .and_then(Option::as_ref)
                        .is_some_and(|o| !o.text.is_empty()))
            {
                first_text = true;
                timing.mark("first_text");
            }
            if matches!(&read, Ok(Some(o)) if !o.idle) {
                timing.mark("result_received");
            }
            if stream.key.is_some() {
                break;
            }
            stream.jobs.end_left_over(child.id());
            if let Some(tools) = &ask.tools {
                for told in stream.subagents.take() {
                    tools.subagent(told);
                }
            }
            if let Some(live) = stream.jobs.take_changed()
                && let Some(tools) = &ask.tools
            {
                told_jobs = true;
                tools.jobs(jobs.source, live, Arc::<claude_jobs::Control>::clone(&jobs));
            }
            // It said the mode it started in: another than asked means a setting (or the model,
            // or root) forbids the one asked.
            if took.is_none()
                && let (Some(asked), Some(mode)) = (asked, stream.mode.as_deref())
            {
                if asked == Mode::Full && mode != "bypassPermissions" {
                    broken = Some(format!(
                        "Claude Code did not enable Full access (started in {mode})."
                    ));
                    break;
                }
                took = claude_session::mode_of(mode);
            }
            if stream.began && !told_gate {
                told_gate = true;
                pass.begun();
            }
            // The session it runs on, told once it said so.
            if native.is_some()
                && let Some(id) = stream.session.take()
                && let Some(tools) = &ask.tools
            {
                on_session = true;
                tools.session(Some(id));
            }
            match read {
                Err(why) => {
                    broken = Some(why);
                    break;
                }
                Ok(None) => {}
                // A turn of its own that asked nothing (a notification it delivers again at a
                // resume): the answer to a1pa's input comes after it. One a1pa interrupted for the
                // user's message ends as before: that message goes on after it.
                Ok(Some(out)) if out.idle && !answering => {
                    tracing::debug!("claude code ended a turn of its own that asked nothing");
                }
                Ok(Some(out)) => {
                    // Taken only while the CLI can still read them: else they stay in the
                    // inbox, and the call gives them back.
                    let open = exited.is_none() && !writing.is_finished();
                    // The turn the user's message stopped: whatever its end says, the message
                    // goes on now.
                    let interrupted = std::mem::take(&mut answering);
                    let stopped = interrupted && !held.is_empty();
                    let next: Vec<alpaa_core::Input> =
                        if ((out.ok && !out.refused) || stopped) && open {
                            held.drain(..)
                                .chain(std::iter::from_fn(|| inbox.try_recv().ok()))
                                .collect()
                        } else {
                            Vec::new()
                        };
                    let next = alpaa_core::Input::claim_all(next).await;
                    if !next.is_empty() {
                        // Messages handed during the turn go on in the same session.
                        let text = next
                            .iter()
                            .map(|s| s.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        let imgs: Vec<_> =
                            next.iter().flat_map(|s| s.imgs.iter().cloned()).collect();
                        let caps = models::claude_code(&ask.pick.model).images;
                        let count = imgs.len();
                        let imgs = crate::images::fit_list(imgs, caps, count).await;
                        if stop.is_cancelled() {
                            held.extend(next.into_iter().map(alpaa_core::Input::Ready));
                            break;
                        }
                        let _ = input.send(claude_session::user(&text, &imgs));
                        stream.input_sent();
                        continue;
                    }
                    // The turn our refusal stopped, with no message to go on with here (it waits
                    // for the next call): it ended as the user asked, never as a failure.
                    let mut out = out;
                    if interrupted && !out.ok {
                        out.ok = true;
                        out.refused = false;
                    }
                    // The turn ended: its input closed, the CLI has only to exit, and nothing
                    // it writes or keeps open from then on (a child of it holding the pipe)
                    // changes the answer.
                    outcome = Some(out);
                    break;
                }
            }
        }
        // Answered while work runs in the background, or with an end of it the model never read
        // or still to come: the turn ends now, its process stays with that work, its input open
        // for the stops, and tells each end (`claude_jobs::hold`).
        stream.flush_usage();
        let answered = outcome.as_ref().is_some_and(|o| o.ok && !o.refused);
        if answered
            && broken.is_none()
            && exited.is_none()
            && !stop.is_cancelled()
            && stream.jobs.pending()
            && let Some(tools) = &ask.tools
        {
            let text = outcome.map(|o| o.text).unwrap_or_default();
            claude_jobs::hold(claude_jobs::Held {
                child,
                lines,
                writing,
                jobs: std::mem::take(&mut stream.jobs),
                subagents: std::mem::take(&mut stream.subagents),
                control: jobs,
                // Shared: the held process tells its work to the conversation after the call.
                tools: Arc::clone(tools),
                mode: took,
                scratch,
            });
            return End::ok(text);
        }
        if let Some(tools) = &ask.tools {
            // What ended after the model's last request is told all the same, its process gone:
            // never lost with the turn, however it ended.
            claude_jobs::report_unseen(stream.jobs.take_unseen(), tools.as_ref()).await;
            // Its process goes with the call: so do its subagents still running.
            stream.subagents.cut();
            for told in stream.subagents.take() {
                tools.subagent(told);
            }
        }
        if told_jobs && let Some(tools) = &ask.tools {
            // Its process goes with the call: so does its work.
            tools.jobs(
                jobs.source,
                Vec::new(),
                Arc::<claude_jobs::Control>::clone(&jobs),
            );
        }
        // Read once: what follows ends the call one way or the other. A stop ends all the call
        // started, before its input closes (it would exit, and what it started would no longer
        // be below it); another end leaves what it started for the user (a dev server in a
        // session of its own) to die with the app (`platform::adopt`), then the CLI and its tree
        // go when it has to (a dev server it left with no live parent stays).
        let stopped = stop.is_cancelled();
        if stopped {
            platform::stop(&mut child).await;
        } else {
            platform::adopt(&child).await;
        }
        writing.abort();
        drop(lines);
        if !stopped && (broken.is_some() || stream.key.is_some()) {
            platform::kill(&mut child).await;
        }
        if stopped {
            log_cut(events, &fail("stopped", stream.seen(), Halt::Lost));
            return lost();
        }
        if let Some(source) = &stream.key {
            // Only its owner can act (signing in again changes nothing): the turn says why.
            tracing::warn!("claude code started on an API key ({source}): stopped");
            let why = format!(
                "Claude Code would bill this call to an API key ({source}) that a settings file \
                 of this folder or of the account gives it, not to the subscription: remove the \
                 key there to work here."
            );
            return End::failed(classify::rejected(ask), why);
        }
        let answered = outcome.as_ref().is_some_and(|o| o.ok) && broken.is_none();
        let (code, errors) = finish(&mut child, errors, stop, answered).await;
        let end = match (&outcome, &broken) {
            (Some(out), None) if out.ok && out.refused => {
                End::failed(Stop::Fail, "stopped: refusal")
            }
            // The turn ended answered: however the CLI exits after, the answer stands.
            (Some(out), None) if out.ok => {
                if code != Some(0) {
                    tracing::debug!("claude code exited with {code:?} after its answer");
                }
                End::ok(out.text.clone())
            }
            _ => {
                // Only the CLI's error channels say why, never the model's words.
                let told = outcome.as_ref().map_or("", |o| o.errors.as_str());
                let broken = broken.as_deref().unwrap_or_default();
                let why = [broken, told, &stream.error_text, fatal(&errors)]
                    .into_iter()
                    .find(|t| !t.trim().is_empty())
                    .map_or_else(
                        || {
                            format!(
                                "{} Run claude to check its login and plan limits.",
                                ended_with("Claude Code", code)
                            )
                        },
                        str::to_string,
                    );
                let said = format!("{broken}\n{told}\n{errors}");
                // The session to resume is not there: the engine starts a new one, handed what
                // it should know, at once. Said so, or failed before it said its session for no
                // reason of the account's (a sign-in, a limit): its words may change, a new
                // session costs nothing more.
                let halt = stream.stop(&said, ask);
                if native.as_ref().is_some_and(|n| n.resume.is_some())
                    && (claude_args::session_gone(&said)
                        || (!on_session && matches!(halt, Stop::Fail | Stop::Down | Stop::Unknown)))
                {
                    if let Some(tools) = &ask.tools {
                        tools.session(None);
                    }
                    return End::failed(Stop::Down, why);
                }
                log_cut(events, &fail(&why, stream.seen(), Halt::Down));
                End::failed(halt, why)
            }
        };
        if end.stop == Some(Stop::Auth) {
            pass.signed_out();
            self.account.forget_status().await;
        }
        end
    }
}

/// Logs what a call cut short had streamed.
fn log_cut(events: &UnboundedSender<Event>, step: &crate::agent::wire::Step) {
    for (kind, text) in &step.entries {
        let _ = events.send(Event::Entry {
            kind: *kind,
            text: text.clone(),
        });
    }
}
