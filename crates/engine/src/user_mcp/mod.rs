//! The user's own MCP servers in a1pa's own turns (an API's, a server's of the user): a1pa is
//! their client, as Claude Code and Codex are for theirs (docs/CONNECTORS.md §6.16). Two tools,
//! the same whatever servers there are (docs/MEMORY.md §7.10, a deviation measured): `mcp_tools`
//! lists the servers, and a server's tools on demand, `mcp_call` calls one. A server starts at
//! its first use, stays 10 minutes after its last, and dies with the app; in Plan mode only the
//! tools a server says only read are called.

mod config;
mod listed;
pub mod said;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alpaa_connectors::mcp_client::{McpError, McpTool, Session, Spec};
use alpaa_core::{Img, Say, ToolSpec};
use serde_json::{Map, Value, json};

pub use config::{Places, Server, Source, found, found_noting};
pub(crate) use listed::PRETEND_HOME;
pub use listed::{McpList, Origin, ServerView, State};

pub(crate) const LIST: &str = "mcp_tools";
pub(crate) const CALL: &str = "mcp_call";

/// How long a server is kept after its last use.
const IDLE: Duration = Duration::from_secs(600);

/// Whether `name` is one of these tools.
pub(crate) fn is_ours(name: &str) -> bool {
    name == LIST || name == CALL
}

/// The two tools, as models read them: fixed, whatever the user's servers.
pub(crate) fn specs() -> Vec<ToolSpec> {
    // Allocated: the two definitions, listed once per call of a turn.
    vec![
        ToolSpec {
            name: LIST.into(),
            description: "The user's own MCP servers. Without server: each server, where it was set up, and its tools by name once it has started. With server: that server's tools, each with what it does and its input schema (with tool: that one only), to call with mcp_call.".into(),
            schema: json!({
                "type": "object",
                "properties": { "server": { "type": "string" }, "tool": { "type": "string" } },
            }),
        },
        ToolSpec {
            name: CALL.into(),
            description: "Calls a tool of one of the user's MCP servers (mcp_tools lists them) with its input, as that tool's schema says.".into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "server": { "type": "string" },
                    "tool": { "type": "string" },
                    "input": { "type": "object" },
                },
                "required": ["server", "tool"],
            }),
        },
    ]
}

/// A server started: its session, its tools as it listed them, its last use.
struct Live {
    session: Arc<tokio::sync::Mutex<Session>>,
    tools: Arc<[McpTool]>,
    used: Instant,
}

/// The servers started, by how they are reached: one process or session each, whatever the
/// conversations that use them.
fn pool() -> &'static parking_lot::Mutex<HashMap<Spec, Live>> {
    static POOL: OnceLock<parking_lot::Mutex<HashMap<Spec, Live>>> = OnceLock::new();
    POOL.get_or_init(Default::default)
}

/// The tools of the server `spec` names if it runs (a listing starts nothing).
fn running(spec: &Spec) -> Option<Arc<[McpTool]>> {
    pool().lock().get(spec).map(|l| Arc::clone(&l.tools))
}

/// Whether two ways to reach a server are the same program or address, wherever it runs (a
/// server of the user's runs in the folder of the conversation that started it).
fn same_server(a: &Spec, b: &Spec) -> bool {
    match (a, b) {
        (
            Spec::Stdio {
                command, args, env, ..
            },
            Spec::Stdio {
                command: c,
                args: g,
                env: e,
                ..
            },
        ) => command == c && args == g && env == e,
        (Spec::Http { url, .. }, Spec::Http { url: u, .. }) => url == u,
        _ => false,
    }
}

/// How many tools the server `spec` names has, if one of its runs is up (whatever folder it
/// runs in), and not idle past its time.
fn running_anywhere(spec: &Spec) -> Option<usize> {
    let now = Instant::now();
    pool()
        .lock()
        .iter()
        .find(|(s, l)| same_server(s, spec) && now.duration_since(l.used) < IDLE)
        .map(|(_, l)| l.tools.len())
}

/// The session of the server `spec` names and its tools: started and listed if it is not running.
async fn live(spec: &Spec) -> Result<(Arc<tokio::sync::Mutex<Session>>, Arc<[McpTool]>), McpError> {
    {
        let mut pool = pool().lock();
        let now = Instant::now();
        // Those not used for a while go (their program is killed with its session).
        pool.retain(|_, l| now.duration_since(l.used) < IDLE);
        if let Some(l) = pool.get_mut(spec) {
            l.used = now;
            return Ok((Arc::clone(&l.session), Arc::clone(&l.tools)));
        }
    }
    let mut session = Session::start(spec).await?;
    // Allocated: the tools, listed once per start and shared with each use.
    let tools: Arc<[McpTool]> = session.tools().await?.into();
    // Shared: the pool keeps the session, each call locks it for its own exchange.
    let session = Arc::new(tokio::sync::Mutex::new(session));
    pool().lock().insert(
        // Copied: the key, kept with the session.
        spec.clone(),
        Live {
            session: Arc::clone(&session),
            tools: Arc::clone(&tools),
            used: Instant::now(),
        },
    );
    Ok((session, tools))
}

/// The server `spec` names stops now wherever it runs (turned off): its sessions go, their
/// programs with them.
fn stop(spec: &Spec) {
    pool().lock().retain(|s, _| !same_server(s, spec));
}

/// A server that broke is started again at its next use; another started since stays.
fn forget(spec: &Spec, session: &Arc<tokio::sync::Mutex<Session>>) {
    let mut pool = pool().lock();
    if pool
        .get(spec)
        .is_some_and(|l| Arc::ptr_eq(&l.session, session))
    {
        pool.remove(spec);
    }
}

/// What the tools work with: the conversation's servers, whether it only reads (Plan), and
/// whether its model reads images.
pub(crate) struct Here {
    pub servers: Vec<Server>,
    pub read_only: bool,
    pub seen: bool,
}

/// The servers set up for a conversation in `folders`, with a1pa's own `[mcp]` settings: read
/// off the async runtime.
pub(crate) async fn here(
    own: toml::Table,
    folders: Vec<PathBuf>,
    places: Places,
    read_only: bool,
    seen: bool,
) -> Here {
    let read = tokio::task::spawn_blocking(move || {
        found(&own, &folders, &places, &|p: &Path| {
            std::fs::read_to_string(p).ok()
        })
    })
    .await;
    let servers = read.unwrap_or_else(|e| {
        tracing::warn!("the user's MCP servers could not be read: {e}");
        Vec::new()
    });
    Here {
        servers,
        read_only,
        seen,
    }
}

/// Runs `mcp_tools` or `mcp_call`. What a tool answers is cut as any tool's output is (head and
/// tail, docs/MEMORY.md §2.5), before the model reads it.
pub(crate) async fn run(here: Here, name: &str, input: &Value) -> Say {
    let mut say = answer(&here, name, input).await;
    say.text = alpaa_memory::text::clip_output(&say.text);
    say
}

async fn answer(here: &Here, name: &str, input: &Value) -> Say {
    // Each answer's words are made once per call (`format!`), owned by the result.
    let text = |text: String| Say {
        text,
        imgs: Vec::new(),
    };
    // Borrowed: the servers on, a few.
    let on: Vec<&Server> = here.servers.iter().filter(|s| !s.off).collect();
    if on.is_empty() {
        return text("error: no MCP server of the user's is set up for a1pa: none in the .mcp.json of this chat's folders, in Claude Code's or Codex's settings, or in a1pa's own ([mcp.<name>] in its settings file).".into());
    }
    let asked = input["server"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let server = match asked {
        None if name == LIST => return text(list_all(&on)),
        None => return text("error: mcp_call takes a server, a tool and its input.".into()),
        Some(asked) => match on.iter().find(|s| s.name == asked) {
            Some(s) => *s,
            None => {
                let names: Vec<&str> = on.iter().map(|s| s.name.as_str()).collect();
                return text(format!(
                    "error: no MCP server {asked}: the user's are {}.",
                    names.join(", ")
                ));
            }
        },
    };
    let Some(spec) = &server.spec else {
        return text(format!(
            "error: {} is set up in a way a1pa cannot reach (an old SSE server?).",
            server.name
        ));
    };
    let (session, tools) = match live(spec).await {
        Ok(l) => l,
        Err(e) => return text(format!("error: {} did not start: {e}", server.name)),
    };
    if name == LIST {
        let one = input["tool"].as_str().filter(|t| !t.is_empty());
        return text(tools_whole(&server.name, &tools, one));
    }
    let Some(tool) = input["tool"].as_str() else {
        return text("error: mcp_call takes a tool, by its name in mcp_tools.".into());
    };
    let Some(known) = tools.iter().find(|t| t.name == tool) else {
        return text(format!(
            "error: {} has no tool {tool}; mcp_tools with server {} lists its tools.",
            server.name, server.name
        ));
    };
    if here.read_only && !known.read_only {
        return text(format!(
            "error: this chat is in Plan mode (read only), and {} does not say {tool} only reads: it was not called.",
            server.name
        ));
    }
    let args = match arguments(input) {
        Ok(args) => args,
        Err(said) => return text(said),
    };
    // Copied: kept for a second try if the server forgot its session.
    let mut answer = session.lock().await.call(tool, args.clone()).await;
    // A session the server forgot: greeted again, the call made once more (it never ran).
    if matches!(answer, Err(McpError::Expired)) {
        forget(spec, &session);
        answer = match live(spec).await {
            Ok((again, _)) => again.lock().await.call(tool, args).await,
            Err(e) => Err(e),
        };
    }
    match answer {
        Ok(a) => {
            let mut said = match a.failed {
                true => format!("error: {}", a.text),
                false => a.text,
            };
            let shown = match here.seen {
                true => a.images,
                false => {
                    if !a.images.is_empty() {
                        let _ = write!(
                            said,
                            "\n[images left out, this model reads none: {}]",
                            a.images.len()
                        );
                    }
                    Vec::new()
                }
            };
            Say {
                text: said,
                imgs: shown
                    .into_iter()
                    // Allocated: each image's bytes in the shared form a result carries.
                    .map(|(mime, data)| Img {
                        mime,
                        data: data.into(),
                    })
                    .collect(),
            }
        }
        Err(e) => {
            if e.broken() {
                forget(spec, &session);
            }
            text(format!("error: {} answered no result: {e}", server.name))
        }
    }
}

/// A call's input: `input`, with what the model put beside it (outside `input`) folded in;
/// an `input` that is no object is said, never replaced.
fn arguments(input: &Value) -> Result<Value, String> {
    // Allocated: the input sent, once per call.
    let mut args = match input.get("input") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err("error: mcp_call takes its input as an object.".into()),
    };
    for (k, v) in input.as_object().into_iter().flatten() {
        if !matches!(k.as_str(), "server" | "tool" | "input") && !args.contains_key(k) {
            // Copied: a key the model set beside the input, sent with it.
            args.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(args))
}

/// Every server, where it was set up, and its tools by name if it runs (a listing starts none).
/// Allocated: the listing's text, once per call.
fn list_all(on: &[&Server]) -> String {
    let mut out = String::new();
    for s in on {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        let from = from(&s.source);
        let _ = write!(out, "{} ({from})", s.name);
        match (&s.spec, s.spec.as_ref().and_then(running)) {
            (None, _) => out.push_str(": set up in a way a1pa cannot reach"),
            (Some(_), None) => out.push_str(": not started yet; mcp_tools with its name starts it"),
            (Some(_), Some(tools)) => {
                let _ = write!(out, ": {} tools", tools.len());
                for t in tools.iter() {
                    let first = t.description.lines().next().unwrap_or("").trim();
                    let _ = write!(out, "\n- {}: {first}", t.name);
                }
            }
        }
    }
    out
}

/// A server's tools whole (`one`: that tool only): name, what it does, its input schema.
/// Allocated: the text, once per call.
fn tools_whole(server: &str, tools: &[McpTool], one: Option<&str>) -> String {
    let mut out = format!("{server}: {} tools", tools.len());
    let shown = tools.iter().filter(|t| one.is_none_or(|o| t.name == o));
    let mut any = false;
    for t in shown {
        any = true;
        let only_reads = if t.read_only { " (only reads)" } else { "" };
        let _ = write!(
            out,
            "\n\n## {}{only_reads}\n{}\nInput schema: {}",
            t.name,
            t.description.trim(),
            t.schema
        );
    }
    if let (Some(one), false) = (one, any) {
        let _ = write!(out, "\n\nerror: no tool {one} on {server}.");
    }
    out
}

/// Where a server was set up, in words for the model (owned: put into the listing).
fn from(source: &Source) -> String {
    match source {
        Source::A1pa => "a1pa's settings".into(),
        Source::Project(folder) => format!(".mcp.json in {}", folder.display()),
        Source::ClaudeCode => "Claude Code's settings".into(),
        Source::Codex => "Codex's settings".into(),
    }
}
