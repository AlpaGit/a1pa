//! What an agent offers, read when the user adds it or asks again (never at startup: it starts
//! the agent): `initialize`, then, once it answers in our version of the protocol, `session/new`
//! in a steady empty folder, with no MCP server, for its models, its profiles and whether it takes
//! images and loads sessions. No prompt is sent: no model call is made.

use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

use super::AcpConfig;
use super::caps::{AgentCaps, Efforts, Models, Profiles};
use crate::cli::process::{Errors, fatal};
use crate::cli::steady;
use crate::platform;

/// How long an agent may take to open its session: it may start its own servers first.
const WAIT: Duration = Duration::from_secs(60);

/// How long the models' efforts may take to read, all of them: an agent with many models (one
/// that lists every provider's) leaves the rest without, the models themselves read all the same.
const EFFORTS_WAIT: Duration = Duration::from_secs(15);

/// How long putting the agent back on its first model may take.
const BACK_WAIT: Duration = Duration::from_secs(5);

/// The version of the protocol spoken (the one `initialize` asks for).
pub(super) const VERSION: u64 = 1;

/// The JSON-RPC code of an agent that wants its user signed in first.
const AUTH_REQUIRED: i64 = -32000;

/// A model an agent offers.
// Clone: the engine merges the list into the connector's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentModel {
    pub id: String,
    /// Its name as the agent shows it.
    pub name: String,
    /// The reasoning efforts it takes, as the agent offers them; empty: none to choose.
    pub efforts: Vec<String>,
}

/// A profile an agent offers: its own way of working (Kiro's agents, another agent's modes).
// Clone: the engine merges the list into the connector's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentProfile {
    pub id: String,
    /// Its name as the agent shows it.
    pub name: String,
    /// What the agent says of it, in its words.
    pub about: Option<String>,
}

/// What an agent told of itself.
// Clone: the engine keeps the facts while it merges them into the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentFacts {
    /// Its models, in its order; empty: it lets none be chosen.
    pub models: Vec<AgentModel>,
    /// The model a new session runs on.
    pub current: Option<String>,
    /// Its profiles, in its order; empty: it offers none.
    pub profiles: Vec<AgentProfile>,
    /// The profile a new session runs on.
    pub profile: Option<String>,
    pub images: bool,
    /// Whether it loads a session again (Smart-Compact off keeps one per conversation).
    pub sessions: bool,
    /// The plan its account runs on, when it names it (Antigravity: "Google AI Pro").
    pub plan: Option<String>,
}

/// Why an agent could not be read: each front end says it in its own language, and only the
/// agent's or the system's own words travel as they are.
#[derive(Debug, PartialEq, Eq)]
pub enum ReadFailure {
    /// Its program is not on this machine (not installed, or its command leads nowhere).
    Missing,
    /// It wants its user signed in first, in its words.
    SignIn(String),
    /// It speaks another version of the protocol.
    Version(u64),
    /// It ended, or said nothing in time, without opening a session.
    Silent,
    /// Why, in the agent's or the system's own words.
    Said(String),
}

/// Reads what `agent` offers.
pub async fn read_agent(agent: &AcpConfig) -> Result<AgentFacts, ReadFailure> {
    let said = |e: std::io::Error| ReadFailure::Said(e.to_string());
    let Some(bin) = agent.program() else {
        return Err(ReadFailure::Missing);
    };
    let cwd = steady("acp").await.map_err(said)?;
    let mut cmd = platform::command(&bin);
    // A Google account: agy in its own Gemini folder, on its own agent (no prompt is sent), with
    // file-based token storage set before the user's variables so explicit user overrides still win.
    if let Some(agy) = &agent.antigravity {
        cmd.args(super::antigravity::args(&agy.dir, None))
            .env(super::antigravity::FILE_TOKEN_STORAGE_ENV, "1");
    }
    cmd.args(&agent.args)
        .envs(agent.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(said)?;
    platform::guard(&child);
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        platform::kill(&mut child).await;
        return Err(ReadFailure::Silent);
    };
    let errors = Errors::read(stderr);
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": VERSION,
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
        "clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
    }});
    let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {
        "cwd": cwd.to_string_lossy(), "mcpServers": [],
    }});
    let mut out = BufReader::new(stdout).lines();
    let mut closing = None;
    // The session opened, forgotten after the read in a1pa's Gemini folder.
    let mut opened: Option<String> = None;
    let mut next_id = 3;
    let read = async {
        // The session is asked for only once `initialize` answered.
        send(&mut stdin, &init).await.map_err(said)?;
        let Some(result) = answer(&mut out, 1).await? else {
            return Err(ReadFailure::Silent);
        };
        // An agent of another version would misread what follows: said, never guessed at.
        match result["protocolVersion"].as_u64() {
            Some(v) if v != VERSION => return Err(ReadFailure::Version(v)),
            _ => {}
        }
        let caps = AgentCaps::of(&result);
        send(&mut stdin, &new).await.map_err(said)?;
        let Some(session) = answer(&mut out, 2).await? else {
            return Err(ReadFailure::Silent);
        };
        // Owned: shutdown follows the read future, after its session answer is dropped.
        opened = session["sessionId"].as_str().map(str::to_string);
        // Listed at once: a crash from now on leaves it for the next process to remove.
        if let (Some(agy), Some(id)) = (&agent.antigravity, &opened) {
            super::ledger::opened(&agy.dir, id);
        }
        if caps.close {
            closing.clone_from(&opened);
        }
        let models = Models::of(&session);
        let profiles = Profiles::of(&session);
        // Each model's efforts, which an agent offers with the model they go with: the current
        // one's in the session's options, another's in the options choosing it gives back.
        // Only through an option: the older `session/set_model` answers with none.
        // Without a session id, no model can be chosen: the efforts are left unread.
        let switch = models.option.as_deref().zip(session["sessionId"].as_str());
        let until = tokio::time::Instant::now() + EFFORTS_WAIT;
        // Owned: one entry per model listed, moved into the facts.
        let mut list = Vec::with_capacity(models.list.len());
        let (mut moved, mut late) = (false, false);
        for (k, c) in models.list.into_iter().enumerate() {
            let efforts = match switch {
                _ if models.current.as_deref() == Some(c.id.as_str()) => Efforts::of(&session),
                Some((option, sid)) if !late => {
                    let id = 3 + k as u64;
                    next_id = id + 1;
                    let msg = json!({"jsonrpc": "2.0", "id": id,
                        "method": "session/set_config_option",
                        "params": {"sessionId": sid, "configId": option, "value": c.id}});
                    send(&mut stdin, &msg).await.map_err(said)?;
                    moved = true;
                    // A model it would not switch to tells no efforts: not a failure.
                    match tokio::time::timeout_at(until, answer(&mut out, id)).await {
                        Ok(Ok(Some(options))) => Efforts::of(&options),
                        Ok(Ok(None)) => return Err(ReadFailure::Silent),
                        Ok(Err(_)) => None,
                        Err(_) => {
                            late = true;
                            None
                        }
                    }
                }
                _ => None,
            };
            list.push(AgentModel {
                id: c.id,
                name: c.name,
                efforts: efforts.map(|e| e.list).unwrap_or_default(),
            });
        }
        // Back on the model the session started on: an agent that keeps the last one chosen
        // as its default is left as it was found.
        if let (true, Some((option, sid)), Some(current)) = (moved, switch, &models.current) {
            // An id after the models' own.
            let id = 3 + list.len() as u64;
            next_id = id + 1;
            let msg = json!({"jsonrpc": "2.0", "id": id, "method": "session/set_config_option",
                "params": {"sessionId": sid, "configId": option, "value": current}});
            send(&mut stdin, &msg).await.map_err(said)?;
            // Its answer only says it is done: whatever it is, the read stands.
            let _ = tokio::time::timeout(BACK_WAIT, answer(&mut out, id)).await;
        }
        Ok(AgentFacts {
            plan: super::antigravity::plan(&session),
            images: caps.images,
            sessions: caps.resume || caps.load,
            current: models.current,
            models: list,
            profile: profiles.current,
            // Moved into the facts the engine keeps (a handful of profiles).
            profiles: profiles
                .list
                .into_iter()
                .map(|p| AgentProfile {
                    id: p.id,
                    name: p.name,
                    about: p.about,
                })
                .collect(),
        })
    };
    let got = tokio::time::timeout(WAIT, read).await;
    // Owned snapshot: close may end the agent before the look can stop its descendants.
    let below = platform::below_now(&child).await;
    if let Some(session) = closing {
        // Owned JSON: one shutdown request; no prompt or model is called by this read.
        let msg = json!({"jsonrpc": "2.0", "id": next_id, "method": "session/close",
            "params": {"sessionId": session}});
        let close = async {
            if send(&mut stdin, &msg).await.is_ok() {
                super::close::wait(&mut out, next_id).await;
            }
        };
        // Includes the write: an agent not reading its input must not retain this look.
        let _ = tokio::time::timeout(super::close::WAIT, close).await;
    }
    drop(stdin);
    // A look leaves nothing behind it (AGENTS.md §8): all it started ends with it.
    platform::stop_with(&mut child, below).await;
    if let (Some(agy), Some(id)) = (&agent.antigravity, &opened) {
        super::antigravity::forget(&agy.dir, id).await;
    }
    let errors = errors.take();
    match got {
        Ok(Ok(facts)) => Ok(facts),
        // Ended without a word on its output: its last error line, when it wrote one.
        Ok(Err(ReadFailure::Silent)) => match fatal(&errors) {
            "" => Err(ReadFailure::Silent),
            line => Err(ReadFailure::Said(line.to_string())),
        },
        Ok(Err(failure)) => Err(failure),
        // Kept waiting: its last error line, often what it waits for.
        Err(_) => match fatal(&errors) {
            "" => Err(ReadFailure::Silent),
            line => Err(ReadFailure::Said(line.to_string())),
        },
    }
}

/// Writes `msg` as a line of the agent's input.
pub(super) async fn send(stdin: &mut ChildStdin, msg: &Value) -> std::io::Result<()> {
    // The line built once, with its end, for one write.
    let line = format!("{msg}\n");
    stdin.write_all(line.as_bytes()).await?;
    stdin.flush().await
}

/// The result of request `id`, skipping what the agent writes before it (notifications, lines
/// that are not JSON). None: its output ended first.
pub(super) async fn answer(
    out: &mut Lines<BufReader<ChildStdout>>,
    id: u64,
) -> Result<Option<Value>, ReadFailure> {
    while let Some(line) = out
        .next_line()
        .await
        .map_err(|e| ReadFailure::Said(e.to_string()))?
    {
        let Ok(mut msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        // A request of the agent's own (it has a method) is no answer, whatever its id.
        if msg["id"].as_u64() != Some(id) || msg.get("method").is_some() {
            continue;
        }
        if let Some(e) = msg.get("error") {
            // Owned: the agent's words outlive its line.
            let why = e["message"].as_str().unwrap_or_default().to_string();
            return Err(if e["code"].as_i64() == Some(AUTH_REQUIRED) {
                ReadFailure::SignIn(why)
            } else if why.is_empty() {
                ReadFailure::Silent
            } else {
                ReadFailure::Said(why)
            });
        }
        return Ok(Some(msg["result"].take()));
    }
    Ok(None)
}
