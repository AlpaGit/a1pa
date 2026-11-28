//! One call on OpenCode's server: its events listened to first (`/event`, every event of the
//! folder's instance, ours picked by session), the session opened (a new one, its permissions
//! set by the mode; with Smart-Compact off, the conversation's own), the prompt sent
//! (`prompt_async`: our system prompt, the model, its variant, the conversation's agent), then
//! what streams read until the session is idle again. A message handed meanwhile is a prompt of
//! its own, which steers the turn; a stop aborts the session's work.

mod call;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alpaa_core::{Ask, Decision, End, Event, Kind, Mode, Stop, Work};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use self::call::{Call, Tag, send};
use super::Server;
use crate::acp::AcpConfig;
use crate::acp::update::Updates;
use crate::agent::send::fail;
use crate::agent::wire::{Halt, Live};
use crate::classify::{self, Class};
use crate::cli::asking::Asking;
use crate::cli::filter_usable_folders;
use crate::cli::process::IDLE;

/// The permissions a session is opened with: everything asks a1pa (which answers by the mode,
/// else the user), but what only reads; full access lets everything go, unless the session is
/// kept across calls (Smart-Compact off), which outlives a change of mode. The folders a1pa
/// reads without asking (its attachments', the conversation's others) are no outside folders;
/// the `question` tool, which only a person at OpenCode answers, is off.
fn permissions(work: Option<&Work>, allow_extra: bool, kept: bool) -> Value {
    // Allocated: the rules, a handful, sent once.
    let mut rules = Vec::new();
    if let Some(w) = work {
        let extra = if allow_extra { w.extra() } else { &[] };
        for dir in w
            .kept()
            .into_iter()
            .chain(extra.iter().map(|p| p.as_path()))
        {
            // Owned: a pattern per folder, OpenCode's form for what is inside it.
            let pattern = format!("{}/*", dir.to_string_lossy().trim_end_matches(['/', '\\']));
            rules.push(
                json!({"permission": "external_directory", "pattern": pattern,
                "action": "allow"}),
            );
        }
    }
    let question = json!({"permission": "question", "pattern": "*", "action": "deny"});
    if !kept && work.is_some_and(|w| w.mode == Mode::Full) {
        rules.insert(
            0,
            json!({"permission": "*", "pattern": "*", "action": "allow"}),
        );
        rules.push(question);
        return Value::Array(rules);
    }
    let reads = [
        "read",
        "glob",
        "grep",
        "list",
        "lsp",
        "todoread",
        "todowrite",
    ];
    rules.insert(
        0,
        json!({"permission": "*", "pattern": "*", "action": "ask"}),
    );
    rules.extend(
        reads
            .iter()
            .map(|p| json!({"permission": p, "pattern": "*", "action": "allow"})),
    );
    rules.push(question);
    Value::Array(rules)
}

/// What the call waited on gave.
enum Got {
    Event(Option<Heard>),
    Stop,
    Answer(Tag, Decision),
    Say(alpaa_core::Input),
    Late,
}

/// An event of the server's, or why its stream could not open (a refused password).
type Heard = Result<Value, (u16, String)>;

/// The server's events, ours and the others, read into a channel until it closes.
fn listen(server: &Server, dir: Option<&str>) -> UnboundedReceiver<Heard> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let r = server
        .request(Method::GET, "/event", dir)
        .header("accept", "text/event-stream");
    tokio::spawn(async move {
        let mut resp = match r.send().await {
            Ok(resp) => resp,
            Err(e) => {
                let _ = tx.send(Err((0, crate::fetch::said(e))));
                return;
            }
        };
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let body = resp.text().await.unwrap_or_default();
            let _ = tx.send(Err((status, body)));
            return;
        }
        let mut events = crate::sse::Events::default();
        while let Ok(Some(chunk)) = resp.chunk().await {
            for data in events.push(&chunk) {
                if let Ok(v) = serde_json::from_str::<Value>(&data)
                    && tx.send(Ok(v)).is_err()
                {
                    return;
                }
            }
        }
    });
    rx
}

/// Asks the server to stop the session's work, and its subagents', a moment at most: a call that
/// ends other than answered leaves nothing running there.
async fn abort(server: &Server, dir: Option<&str>, sessions: impl Iterator<Item = &str>) {
    for session in sessions {
        let r = server.request(Method::POST, &format!("/session/{session}/abort"), dir);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), server.json(r)).await;
    }
}

/// A request the server refused or never answered, as the call's end.
fn failed(why: (u16, String), ask: &Ask) -> End {
    let (status, said) = why;
    let class = match status {
        0 => classify::words(&said).unwrap_or(Class::Down),
        s => classify::http(s, None, &said).0,
    };
    End::failed(classify::stop(class, ask), said)
}

pub(super) async fn turn(
    agent: &AcpConfig,
    ask: &Ask,
    events: &UnboundedSender<Event>,
    inbox: &mut UnboundedReceiver<alpaa_core::Input>,
    stop: &CancellationToken,
) -> End {
    let server = match Server::of(agent) {
        Ok(s) => s,
        Err(why) => return End::failed(Stop::Down, why),
    };
    // Shared: the call answers permissions and tells its session through the turn's host.
    let tools = ask.tools.as_ref().map(Arc::clone);
    let work = tools.as_ref().and_then(|t| t.work());
    // For a local server, create missing folders when possible and skip any that still cannot be
    // opened or created (falling back to the server's own directory if none is usable locally).
    // For a remote server, leave its paths untouched: they live on the server's machine.
    let (work, dir, allow_extra) = match work {
        Some(w) if server.is_local() => match filter_usable_folders(w.folders(), stop).await {
            Ok(None) => {
                // Owned: OpenCode's `directory` query parameter outlives the borrow on `w`.
                let d = w.cwd().to_string_lossy().into_owned();
                (Some(w), Some(d), true)
            }
            Ok(Some(usable)) if !usable.is_empty() => {
                // Owned: OpenCode's `directory` query parameter; `usable` moves into `w`.
                let d = usable[0].to_string_lossy().into_owned();
                // INVARIANT: `usable` is non-empty by the match guard.
                let next = w.with_folders(usable).expect("usable folders is non-empty");
                (Some(next), Some(d), true)
            }
            Ok(Some(_)) => {
                // Keep mode and kept files for permissions, with no broken extra dirs and no
                // invalid `directory` query parameter sent to the local server.
                (Some(w), None, false)
            }
            Err(end) => return end,
        },
        Some(w) => {
            // Owned: remote server path sent as OpenCode's `directory` query parameter.
            let d = w.cwd().to_string_lossy().into_owned();
            (Some(w), Some(d), true)
        }
        None => (None, None, false),
    };
    let mut stream = listen(&server, dir.as_deref());
    let native = tools.as_ref().and_then(|t| t.native());
    let opening = open(
        &server,
        dir.as_deref(),
        &mut stream,
        ask,
        work.as_ref(),
        allow_extra,
        native.as_ref(),
    );
    // A stop is heard at once, whatever the server does meanwhile.
    let session = tokio::select! {
        opened = opening => match opened {
            Ok(id) => id,
            Err(end) => return end,
        },
        _ = stop.cancelled() => return End::failed(Stop::Lost, "Stopped."),
    };
    if native.is_some()
        && let Some(t) = &tools
    {
        // Cloned: the engine keeps the session with the conversation, new or gone on with.
        t.session(Some(session.clone()));
    }
    let mut call = Call {
        ask,
        server: &server,
        dir,
        session,
        tools,
        work,
        images: agent.images,
        // Cloned: the stream sends on its own handle of the call's events.
        updates: Updates::new(Live::new(events.clone())),
        asking: Asking::new(),
        // Empty until the call fills them: nothing is allocated before then.
        allowed: HashSet::new(),
        parts: HashMap::new(),
        replies: HashSet::new(),
        counted: HashSet::new(),
        busy: false,
        retrying: false,
        children: HashSet::new(),
        users: HashSet::new(),
        handed: Vec::new(),
        outcome: None,
    };
    // Allocated once per call: the server takes the turn as one text.
    let text: String = ask.blocks.iter().map(|b| b.text.as_str()).collect();
    let body = call.prompt(&text, &ask.imgs);
    let sent = tokio::select! {
        sent = send(&server, call.dir.as_deref(), &call.session, body) => sent,
        _ = stop.cancelled() => Ok(()),
    };
    if let Err(why) = sent {
        drop_session(
            &server,
            call.dir.as_deref(),
            &call.session,
            native.is_none(),
        )
        .await;
        return failed(why, ask);
    }
    let mut broken: Option<(u16, String)> = None;
    // Only what our session (or a subagent of it) says keeps the call alive: the server's
    // heartbeats and its other sessions' work never hide a stuck turn.
    let mut deadline = tokio::time::Instant::now() + IDLE;
    while call.outcome.is_none() && !stop.is_cancelled() {
        let timed = !call.asking.waiting();
        let busy = call.asking.busy();
        let got = tokio::select! {
            e = stream.recv() => Got::Event(e),
            _ = stop.cancelled() => Got::Stop,
            Some((_, tag, decision)) = call.asking.next(), if busy => Got::Answer(tag, decision),
            Some(say) = inbox.recv() => Got::Say(say),
            _ = tokio::time::sleep_until(deadline), if timed => Got::Late,
        };
        match got {
            Got::Event(Some(Ok(e))) => {
                if call.on(&e).await {
                    deadline = tokio::time::Instant::now() + IDLE;
                }
            }
            Got::Event(Some(Err(why))) => {
                broken = Some(why);
                break;
            }
            Got::Event(None) => {
                broken = Some((0, "The server's events stopped.".into()));
                break;
            }
            Got::Stop => break,
            Got::Answer(tag, decision) => call.answer(tag, decision).await,
            Got::Say(say) => {
                let Some(say) = say.claim().await else {
                    continue;
                };
                let body = call.prompt(&say.text, &say.imgs);
                call.handed.push(say);
                let sent = tokio::select! {
                    sent = send(&server, call.dir.as_deref(), &call.session, body) => sent,
                    _ = stop.cancelled() => Ok(()),
                };
                if let Err(why) = sent {
                    broken = Some(why);
                    break;
                }
            }
            Got::Late => {
                let minutes = IDLE.as_secs() / 60;
                // Owned: the words the end keeps.
                broken = Some((0, format!("The server was silent for {minutes} minutes.")));
                break;
            }
        }
    }
    // What the session took a model has: only the handed messages it never held come back.
    let held = call.users.len().saturating_sub(1).min(call.handed.len());
    let left = call.handed.split_off(held);
    let answered = matches!(call.outcome, Some(Ok(_))) && broken.is_none();
    if !answered {
        let sessions =
            std::iter::once(call.session.as_str()).chain(call.children.iter().map(String::as_str));
        abort(&server, call.dir.as_deref(), sessions).await;
    }
    drop_session(
        &server,
        call.dir.as_deref(),
        &call.session,
        native.is_none(),
    )
    .await;
    if stop.is_cancelled() {
        log_cut(events, call.updates.seen(), "stopped", Halt::Lost);
        let mut end = End::failed(Stop::Lost, "Stopped.");
        end.left = left;
        return end;
    }
    let mut end = match (call.outcome.take(), broken) {
        (Some(Ok(text)), None) => End::ok(text),
        (outcome, broken) => {
            let (class, why) = match (outcome, broken) {
                (Some(Err((class, why))), _) => (class, why),
                (_, Some((0, why))) => (classify::words(&why).unwrap_or(Class::Down), why),
                (_, Some((status, why))) => (classify::http(status, None, &why).0, why),
                // Owned: the words the end keeps.
                _ => (Class::Unknown, "The server ended the call.".to_string()),
            };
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

/// Readies the call's session once the event stream is open (its first event, so what the
/// prompt starts is never missed): the conversation's own when it is kept and still there, else
/// a new one, its permissions set by the mode.
async fn open(
    server: &Server,
    dir: Option<&str>,
    stream: &mut UnboundedReceiver<Heard>,
    ask: &Ask,
    work: Option<&Work>,
    allow_extra: bool,
    native: Option<&alpaa_core::Native>,
) -> Result<String, End> {
    match tokio::time::timeout(std::time::Duration::from_secs(10), stream.recv()).await {
        Ok(Some(Ok(_))) => {}
        Ok(Some(Err(why))) => return Err(failed(why, ask)),
        _ => {
            return Err(End::failed(
                Stop::Down,
                "The server's events could not be listened to.",
            ));
        }
    }
    if let Some(id) = native.and_then(|n| n.resume.as_deref()) {
        let r = server.request(Method::GET, &format!("/session/{id}"), dir);
        return match server.json(r).await {
            // Owned: the call keeps the session's id.
            Ok(_) => Ok(id.to_string()),
            // The conversation's session is gone: a new one, handed what it should know.
            Err((404, why)) => {
                if let Some(t) = &ask.tools {
                    t.session(None);
                }
                Err(End::failed(Stop::Down, why))
            }
            Err(why) => Err(failed(why, ask)),
        };
    }
    // Titled: OpenCode names an untitled session by a model's call of its own.
    let body = json!({
        "title": "a1pa",
        "permission": permissions(work, allow_extra, native.is_some()),
    });
    let r = server
        .request(Method::POST, "/session", dir)
        .header("content-type", "application/json")
        .body(body.to_string());
    let opened = server.json(r).await.map_err(|why| failed(why, ask))?;
    match opened["id"].as_str() {
        // Owned: the call keeps the session's id.
        Some(id) => Ok(id.to_string()),
        None => Err(End::failed(Stop::Down, "The server opened no session.")),
    }
}

/// A session of one call (Smart-Compact on) removed once the call is over: the user's list of
/// sessions on the server keeps only theirs and the conversations' kept ones.
async fn drop_session(server: &Server, dir: Option<&str>, session: &str, one_call: bool) {
    if !one_call {
        return;
    }
    let r = server.request(Method::DELETE, &format!("/session/{session}"), dir);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), server.json(r)).await;
}

fn log_cut(events: &UnboundedSender<Event>, seen: &[(Kind, String)], why: &str, halt: Halt) {
    for (kind, text) in fail(why, seen, halt).entries {
        let _ = events.send(Event::Entry { kind, text });
    }
}
