//! One call's process: Pi started in the conversation's first folder (a chat: a steady empty
//! one) with a1pa's extension, made ready (the conversation's session file gone on with, the
//! model and the thinking level set), then prompted; its events read until it settles with
//! nothing left to do (`agent_settled`, then `get_state`), all of it bounded as the other CLIs'
//! calls are. A message handed meanwhile steers the turn; a stop aborts it, then ends its tree.

mod call;

use std::collections::HashSet;
use std::process::Stdio;
use std::sync::Arc;

use alpaa_core::{Ask, Decision, End, Event, Kind, Mode, Stop};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use self::call::{Call, Tag, Update};
use super::{extension, split_model};
use crate::acp::AcpConfig;
use crate::acp::update::Updates;
use crate::agent::send::fail;
use crate::agent::wire::{Halt, Live};
use crate::classify::{self, Class};
use crate::cli::asking::Asking;
use crate::cli::process::{DRAIN, Errors, IDLE, ended_with, fatal, finish, writer};
use crate::cli::{prepare_work_owned, steady};
use crate::platform;

/// What the call waited on gave.
enum Got {
    Line(std::io::Result<Option<String>>),
    Stop,
    Exited,
    Answer(Tag, Decision),
    Say(alpaa_core::Input),
    Late,
}

/// The mode the extension reads: full access lets everything go without a word; any other asks
/// a1pa before what is not a read.
fn mode_word(work: Option<&alpaa_core::Work>) -> &'static str {
    match work.map(|w| w.mode) {
        Some(Mode::Full) => "full",
        Some(_) => "ask",
        None => "chat",
    }
}

pub(super) async fn turn(
    agent: &AcpConfig,
    ask: &Ask,
    events: &UnboundedSender<Event>,
    inbox: &mut UnboundedReceiver<alpaa_core::Input>,
    stop: &CancellationToken,
) -> End {
    let Some(bin) = agent.program() else {
        // Owned: the end names the program, which each front end says in its own language.
        return End::failed(Stop::Missing, agent.command.clone());
    };
    // Shared: the call answers confirmations and tells its session through the turn's host.
    let tools = ask.tools.as_ref().map(Arc::clone);
    let work = tools.as_ref().and_then(|t| t.work());
    let work = match work {
        Some(w) => match prepare_work_owned(w, "pi", stop).await {
            Ok(w) => Some(w),
            Err(end) => return end,
        },
        None => None,
    };
    // A chat works in a folder of its own that never changes, as the other agents' chats.
    let cwd = match &work {
        Some(w) => w.cwd().to_path_buf(),
        None => match steady("pi").await {
            Ok(dir) => dir,
            Err(e) => return End::failed(Stop::Down, format!("Could not prepare Pi: {e}")),
        },
    };
    let ext = match extension::place().await {
        Ok(file) => file,
        Err(e) => return End::failed(Stop::Down, format!("Could not prepare Pi: {e}")),
    };
    let system = match extension::SystemFile::write(&ext, &ask.system).await {
        Ok(file) => file,
        Err(e) => return End::failed(Stop::Down, format!("Could not prepare Pi: {e}")),
    };
    let native = tools.as_ref().and_then(|t| t.native());
    // Cloned: the file is checked, then named in a step, after the host lends it.
    let resume = native.as_ref().and_then(|n| n.resume.clone());
    // Pi opens a new empty session at a path it does not find: a file gone (or never written,
    // Pi writes it after its first answer) is a new session, handed what it should know.
    if let Some(file) = &resume
        && !tokio::fs::try_exists(file).await.unwrap_or(true)
    {
        if let Some(tools) = &tools {
            tools.session(None);
        }
        return End::failed(Stop::Down, "Pi's session file is gone.");
    }
    let mut cmd = match crate::bench::command(&bin, ask) {
        Ok(command) => command,
        Err(error) => {
            return End::failed(
                Stop::Down,
                format!("Could not prepare the application bench: {error}"),
            );
        }
    };
    cmd.args(["--mode", "rpc"]);
    // Smart-Compact on: a session of no file, each call; off: the conversation's own.
    if native.is_none() {
        cmd.arg("--no-session");
    }
    cmd.arg("--extension")
        .arg(&ext)
        .args(&agent.args)
        .envs(agent.env.iter().map(|(k, v)| (k, v)))
        .env("A1PA_PI_MODE", mode_word(work.as_ref()))
        .env("A1PA_PI_SYSTEM_FILE", &system.path)
        .env(
            "A1PA_PI_SYSTEM_MODE",
            if native.is_none() {
                "replace"
            } else {
                "append"
            },
        )
        // Git takes long paths in a working copy deep in the data folder.
        .envs(crate::platform::deep_env(&cwd))
        // a1pa's command line typed in its shell knows whose child it starts.
        .envs(crate::platform::a1pa_env(work.as_ref()))
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match tools.as_ref().and_then(|t| t.mcp_url()) {
        Some(url) => cmd.env("A1PA_MCP_URL", url),
        None => cmd.env_remove("A1PA_MCP_URL"),
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            // Owned: the words the end keeps.
            let why = format!("Could not start {}: {e}", agent.name);
            return End::failed(classify::rejected(ask), why);
        }
    };
    let conversation = work
        .as_ref()
        .and_then(|w| w.conversation_env())
        .map(|(_, id)| id);
    platform::guard_for(&child, conversation);
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        platform::kill(&mut child).await;
        return End::failed(Stop::Down, "Pi started without its pipes.");
    };
    let errors = Errors::read(stderr);
    let (input, mut writing) = writer(stdin);
    // Allocated: the few commands that ready the session, sent one after the other.
    let mut steps = Vec::new();
    if let Some(file) = &resume {
        steps.push(json!({"id": "again", "type": "switch_session", "sessionPath": file}));
    }
    if let Some((provider, model)) = split_model(&ask.pick.model) {
        steps.push(
            json!({"id": "model", "type": "set_model", "provider": provider, "modelId": model}),
        );
        // Pi puts the new model's own level back: the pick's goes after it.
        if let Some(level) = &ask.pick.effort {
            steps.push(json!({"id": "level", "type": "set_thinking_level", "level": level}));
        }
    }
    steps.push(json!({"id": "state", "type": "get_state"}));
    let mut call = Call {
        ask,
        tools,
        work,
        images: agent.images,
        input: Some(input),
        steps,
        // Cloned: the stream sends on its own handle of the call's events.
        updates: Updates::new(Live::new(events.clone())),
        asking: Asking::new(),
        // Empty until the call fills them: nothing is allocated before then.
        allowed: HashSet::new(),
        pending: Vec::new(),
        error: None,
        handed: Vec::new(),
        queued: Vec::new(),
        acks: 0,
        prompted: false,
        users: 0,
        handed_at_state: 0,
        refused: Vec::new(),
        settles: 0,
        outcome: None,
    };
    call.next_step();
    let mut lines = BufReader::new(stdout).lines();
    let mut broken: Option<String> = None;
    let mut stray = 0u32;
    let mut exited: Option<Instant> = None;
    while call.outcome.is_none() {
        let until = exited.map_or_else(|| Instant::now() + IDLE, |at| at + DRAIN);
        // Pi waiting on the user is not stuck, however long they take.
        let timed = exited.is_some() || !call.asking.waiting();
        let busy = call.asking.busy();
        let got = tokio::select! {
            l = lines.next_line() => Got::Line(l),
            _ = stop.cancelled() => Got::Stop,
            _ = child.wait(), if exited.is_none() => Got::Exited,
            Some((_, tag, decision)) = call.asking.next(), if busy => Got::Answer(tag, decision),
            Some(say) = inbox.recv() => Got::Say(say),
            _ = tokio::time::sleep_until(until), if timed => Got::Late,
        };
        let line = match got {
            Got::Line(line) => line,
            Got::Stop => break,
            Got::Exited => {
                exited = Some(Instant::now());
                continue;
            }
            Got::Answer(tag, decision) => {
                call.answer(tag, decision);
                continue;
            }
            Got::Say(say) => {
                if call.prompted {
                    if let Some(say) = say.claim().await {
                        if stop.is_cancelled() {
                            call.queued.push(alpaa_core::Input::Ready(say));
                        } else {
                            call.hand(say);
                        }
                    }
                } else {
                    call.queued.push(say);
                }
                continue;
            }
            Got::Late => {
                if exited.is_none() {
                    let minutes = IDLE.as_secs() / 60;
                    // Owned: the words the end keeps.
                    broken = Some(format!("Pi was silent for {minutes} minutes."));
                }
                break;
            }
        };
        let line = match line {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                // Owned: the words the end keeps.
                broken = Some(format!("Could not read Pi: {e}"));
                break;
            }
        };
        // One record per line: only a line feed ends one, a carriage return before it dropped.
        let line = line.strip_suffix('\r').unwrap_or(&line);
        // A piece of the reply: read without the partial message Pi sends with each one, which
        // grows with the reply.
        if let Ok(update) = serde_json::from_str::<Update>(line)
            && update.kind == "message_update"
        {
            if let Some(e) = update.event {
                call.delta(e.kind, e.delta.as_deref().unwrap_or_default());
            }
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            // Its own logs: they may quote the conversation, never above `trace` (AGENTS.md §5).
            if !line.trim().is_empty() {
                stray += 1;
                tracing::trace!("pi: {}", classify::clip(line, 200));
            }
            continue;
        };
        call.on(&msg);
        if call.prompted {
            for say in alpaa_core::Input::claim_all(std::mem::take(&mut call.queued)).await {
                if stop.is_cancelled() {
                    call.queued.push(alpaa_core::Input::Ready(say));
                } else {
                    call.hand(say);
                }
            }
        }
    }
    if stray > 0 {
        tracing::debug!("pi: {stray} lines off the protocol");
    }
    // Read once: what follows ends the call one way or the other.
    let stopped = stop.is_cancelled();
    // What is below Pi, read before it is told: on its input closed it exits, and what it
    // started is no longer below it (`platform::below_now`).
    let below = match stopped {
        true => Some(platform::below_now(&child).await),
        false => None,
    };
    if stopped {
        // Pi is told, what was said written within a moment, then its tree ends.
        call.cancel();
        call.input = None;
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), &mut writing).await;
    } else {
        // What it leaves running for the user (a dev server in a session of its own) dies with
        // the app once it is gone (`platform::adopt`).
        platform::adopt(&child).await;
    }
    writing.abort();
    drop(lines);
    // Its input closed, Pi exits; what it started for the user (a dev server) lives on, as with
    // the other coding agents, and dies with the app (`platform::guard`). A stop ends all the
    // call started; a broken call, Pi and its tree.
    match below {
        Some(below) => platform::stop_with(&mut child, below).await,
        None if broken.is_some() => platform::kill(&mut child).await,
        None => {}
    }
    // Refused first: Pi refused them before it took the ones still handed.
    let mut left = std::mem::take(&mut call.refused);
    left.extend(call.handed.drain(..).flatten());
    left.extend(
        call.queued
            .drain(..)
            .filter_map(alpaa_core::Input::returned),
    );
    if stopped {
        log_cut(events, call.updates.seen(), "stopped", Halt::Lost);
        let mut end = End::failed(Stop::Lost, "Stopped.");
        end.left = left;
        return end;
    }
    let answered = matches!(call.outcome, Some(Ok(_))) && broken.is_none();
    let (code, errors) = finish(&mut child, errors, stop, answered).await;
    let mut end = match (call.outcome.take(), broken) {
        (Some(Ok(text)), None) => End::ok(text),
        (outcome, broken) => {
            let (class, told) = match outcome {
                Some(Err((class, why))) => (Some(class), why),
                _ => (None, String::new()),
            };
            let broken = broken.unwrap_or_default();
            tracing::debug!("pi: no answer, {} bytes of error output", errors.len());
            tracing::trace!("pi: {errors}");
            let why = [broken.as_str(), told.as_str(), fatal(&errors)]
                .into_iter()
                .find(|t| !t.trim().is_empty())
                .map_or_else(|| ended_with(&agent.name, code), str::to_string);
            let said = format!("{broken}\n{told}\n{errors}");
            let class = class
                .filter(|c| !matches!(c, Class::Down | Class::Unknown))
                .or_else(|| classify::words(&said))
                .or(class)
                .unwrap_or(Class::Unknown);
            log_cut(events, call.updates.seen(), &why, Halt::Down);
            End::failed(classify::stop(class, ask), why)
        }
    };
    end.left = left;
    inbox.close();
    while let Ok(say) = inbox.try_recv() {
        end.left.extend(say.returned());
    }
    end
}

fn log_cut(events: &UnboundedSender<Event>, seen: &[(Kind, String)], why: &str, halt: Halt) {
    for (kind, text) in fail(why, seen, halt).entries {
        let _ = events.send(Event::Entry { kind, text });
    }
}
