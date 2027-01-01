//! The local MCP server: the memory's tools for connectors that run their own loop (the official
//! CLIs, docs/CONNECTORS.md §1.2). Streamable HTTP, JSON responses, stateless; loopback only.
//! One URL per conversation: `http://127.0.0.1:<port>/mcp/<conversation id>`.
//!
//! It repairs itself: a port that can't be bound is tried again at the next turn that needs it,
//! a listener that dies is started again, and a client that sends too much, or nothing, only
//! loses its own connection.

use std::sync::{Arc, Weak};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::Inner;

/// A request line or a header, at most.
const LINE: u64 = 8 << 10;
/// Headers in a request, at most.
const HEADERS: usize = 100;
/// A request's body, at most: tool calls are a few hundred bytes.
const BODY: usize = 4 << 20;
/// How long a connection may stay silent between requests, and take to send one.
const IDLE: Duration = Duration::from_secs(120);
/// The wait after a failed `accept`, doubled while it fails, up to `ACCEPT_MAX`.
const ACCEPT: Duration = Duration::from_millis(50);
const ACCEPT_MAX: Duration = Duration::from_secs(2);

/// The server's port while it runs.
#[derive(Default)]
pub(crate) struct Server {
    port: parking_lot::Mutex<Option<u16>>,
}

/// The MCP URL serving conversation `id`'s tools, the server started (or started again) if it
/// does not run. None: no port could be bound now; the call goes without recall (logged), and the
/// next turn tries again.
pub(crate) fn url_for(inner: &Arc<Inner>, id: &str) -> Option<String> {
    let port = {
        let mut port = inner.mcp.port.lock();
        if port.is_none() {
            *port = start(inner);
        }
        *port
    };
    port.map(|p| format!("http://127.0.0.1:{p}/mcp/{id}"))
}

fn start(inner: &Arc<Inner>) -> Option<u16> {
    let bound = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| {
        l.set_nonblocking(true)?;
        let port = l.local_addr()?.port();
        Ok((l, port))
    });
    let (std_listener, port) = match bound {
        Ok(x) => x,
        Err(e) => {
            tracing::warn!(
                "the memory's MCP server could not start ({e}): this turn goes without recall; tried again at the next one"
            );
            return None;
        }
    };
    let weak = Arc::downgrade(inner);
    inner.rt.spawn(async move {
        match TcpListener::from_std(std_listener) {
            Ok(listener) => accept(listener, weak.clone()).await,
            Err(e) => tracing::warn!("the memory's MCP server stopped: {e}"),
        }
        // Gone: the next turn that needs it starts it again.
        if let Some(inner) = weak.upgrade() {
            let mut p = inner.mcp.port.lock();
            if *p == Some(port) {
                *p = None;
            }
        }
    });
    Some(port)
}

async fn accept(listener: TcpListener, inner: Weak<Inner>) {
    let mut pause = ACCEPT;
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                pause = ACCEPT;
                let inner = inner.clone();
                tokio::spawn(async move {
                    if let Err(e) = serve(stream, inner).await {
                        tracing::debug!("mcp connection: {e}");
                    }
                });
            }
            Err(e) => {
                // Out of descriptors, say: the error passes, a busy loop would not help it.
                tracing::debug!("mcp accept: {e}");
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(ACCEPT_MAX);
            }
        }
        if inner.strong_count() == 0 {
            return;
        }
    }
}

/// A line of at most `LINE` bytes (its end of line included). Ok(None): the connection ended.
async fn line<R: AsyncBufRead + Unpin>(read: &mut R) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = (&mut *read).take(LINE).read_until(b'\n', &mut buf).await?;
    if n == 0 {
        return Ok(None);
    }
    if !buf.ends_with(b"\n") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "line too long",
        ));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// A request: its method, path and body. Err(status): answered so, then the connection closes.
/// Only a1pa's own CLIs are answered: a request must name this server as its `Host` (a page of a
/// web site that reached the port through a name of its own, by DNS rebinding, names another),
/// and none may carry an `Origin` but this server's own (a browser sends a page's origin with
/// each of its requests; a CLI sends none, a client that sends one names this server).
/// `port`: the port this server listens on.
async fn request<R: AsyncBufRead + Unpin>(
    read: &mut R,
    port: u16,
) -> std::io::Result<Option<Result<(String, String, Vec<u8>), u16>>> {
    let Some(first) = line(read).await? else {
        return Ok(None);
    };
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut length = 0usize;
    let mut headers = 0usize;
    let mut ours = false;
    let mut origin = false;
    loop {
        let Some(h) = line(read).await? else {
            return Ok(None);
        };
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        headers += 1;
        if headers > HEADERS {
            return Ok(Some(Err(431)));
        }
        let Some((k, v)) = h.split_once(':') else {
            continue;
        };
        if k.eq_ignore_ascii_case("content-length") {
            match v.trim().parse::<usize>() {
                Ok(n) if n <= BODY => length = n,
                Ok(_) => return Ok(Some(Err(413))),
                Err(_) => return Ok(Some(Err(400))),
            }
        } else if k.eq_ignore_ascii_case("host") {
            ours = is_ours(v.trim(), port);
        } else if k.eq_ignore_ascii_case("origin") {
            let own = v
                .trim()
                .strip_prefix("http://")
                .is_some_and(|host| is_ours(host, port));
            origin |= !own;
        }
    }
    if !ours || origin {
        // Told once per run: a client of the user's own refused here loses the memory's tools.
        static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::warn!(
                "local MCP server: a request refused (Host not this server, or an Origin of \
                 another site)"
            );
        }
        return Ok(Some(Err(403)));
    }
    let mut body = vec![0u8; length];
    read.read_exact(&mut body).await?;
    Ok(Some(Ok((method, path, body))))
}

/// Whether a `Host` header names this server: the loopback address it is reached at, or the
/// loopback's names, on its port.
fn is_ours(host: &str, port: u16) -> bool {
    let Some((name, at)) = host.rsplit_once(':') else {
        return false;
    };
    at.parse::<u16>() == Ok(port)
        && (name == "127.0.0.1" || name == "[::1]" || name.eq_ignore_ascii_case("localhost"))
}

/// One connection: requests one after another (keep-alive).
async fn serve(stream: TcpStream, inner: Weak<Inner>) -> std::io::Result<()> {
    let port = stream.local_addr()?.port();
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    loop {
        let req = match tokio::time::timeout(IDLE, request(&mut read, port)).await {
            Ok(r) => r?,
            Err(_) => return Ok(()),
        };
        let Some(req) = req else {
            return Ok(());
        };
        let (status, reply, close) = match req {
            Ok((method, path, body)) => {
                let id = path.strip_prefix("/mcp/").unwrap_or("").to_string();
                let (status, reply) = match method.as_str() {
                    "POST" => match serde_json::from_slice::<Value>(&body) {
                        Ok(msg) => answer(&inner, &id, msg).await,
                        Err(_) => (400, Some(rpc_error(Value::Null, -32700, "Parse error"))),
                    },
                    // No server-initiated stream: the spec lets a server answer GET with 405.
                    _ => (405, None),
                };
                (status, reply, false)
            }
            Err(status) => (status, None, true),
        };
        let body = reply.map(|v| v.to_string()).unwrap_or_default();
        let head = format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}\r\n",
            match status {
                200 => "OK",
                202 => "Accepted",
                400 => "Bad Request",
                403 => "Forbidden",
                413 => "Content Too Large",
                431 => "Request Header Fields Too Large",
                _ => "Method Not Allowed",
            },
            body.len(),
            if close { "Connection: close\r\n" } else { "" },
        );
        write.write_all(head.as_bytes()).await?;
        write.write_all(body.as_bytes()).await?;
        write.flush().await?;
        if close {
            return Ok(());
        }
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// A JSON-RPC message (or batch): 202 for notifications only, else the answers.
async fn answer(inner: &Weak<Inner>, conv: &str, msg: Value) -> (u16, Option<Value>) {
    let batch = msg.as_array().cloned();
    let items = batch.clone().unwrap_or_else(|| vec![msg]);
    let mut out = Vec::new();
    for item in items {
        if let Some(r) = one(inner, conv, item).await {
            out.push(r);
        }
    }
    match (out.is_empty(), batch.is_some()) {
        (true, _) => (202, None),
        (false, true) => (200, Some(Value::Array(out))),
        (false, false) => (200, out.pop()),
    }
}

/// Conversation tools include recall, goals and skills from the first turn on
/// (the tools stay fixed), those that start, write to, read and stop other conversations
/// (`subchats`), the conversation's own wake-ups (`wake`), its questions to the user (`ask`,
/// `questions`), its room's (`rooms`), the work lists' (`worklists`), the project's scripts'
/// (`scripts`), and, for one that began with them (`timed`, `Meta::prompt`), the scheduled
/// tasks' (`schedules`); `scoped`: the words a conversation that began with them reads
/// (`conversations::SCOPED_TOOLS`); `images`: the `Meta::prompt` it began with, while a connector
/// makes images (`image_gen::spec`); `agents`: `start_chat` takes `agent` (one that began with it,
/// `conversations::AGENT_PARAM`); `began` gives the bench's and `show_image` to one that began
/// with them. Made once per set of switches (`tools::kit`), then shared.
pub(crate) fn listed(served: crate::tools::kit::Served) -> std::sync::Arc<[alpaa_core::ToolSpec]> {
    crate::tools::kit::specs(crate::tools::kit::Kit::Served(served))
}

pub(crate) async fn one(inner: &Weak<Inner>, conv: &str, msg: Value) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params.get("protocolVersion").cloned().unwrap_or_else(|| json!("2025-06-18")),
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "a1pa", "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => {
            let timed = inner.upgrade().is_some_and(|i| i.timed_tools(conv));
            let images = inner
                .upgrade()
                .filter(|i| i.makes_images())
                .map(|i| i.began(conv));
            let scoped = inner.upgrade().is_some_and(|i| i.scoped_tools(conv));
            let agents = inner.upgrade().is_some_and(|i| i.agent_param(conv));
            let browser = inner
                .upgrade()
                .is_some_and(|i| i.browser_tools_offered(conv));
            let discord = inner
                .upgrade()
                .is_some_and(|i| i.discord_tool_offered(conv));
            let began = inner.upgrade().map_or(0, |i| i.began(conv));
            let specs = if inner.upgrade().is_some_and(|i| i.python_only(conv)) {
                crate::python::specs()
            } else {
                listed(crate::tools::kit::Served {
                    bench: began >= crate::conversations::BENCH_TOOLS,
                    show: began >= crate::conversations::SHOW_IMAGE,
                    discord,
                    end: began >= crate::conversations::END_CHILD,
                    timed,
                    images,
                    scoped,
                    agents,
                    browser,
                    fork: began >= crate::conversations::FORK_TOOL,
                    runs: inner.upgrade().is_some_and(|i| i.runs_offered(conv)),
                    done: began >= crate::conversations::WHEN_DONE,
                    rename: inner
                        .upgrade()
                        .is_some_and(|i| i.late_offered(conv, crate::conversations::RENAME_CHAT)),
                })
            };
            // Each tool marked to load at once where a client defers MCP tools until searched:
            // Antigravity's (agy 1.5.13) offers them through a generic `call_mcp_tool` otherwise,
            // which a light model missed in a real turn (2026-11-21). Other clients ignore the key.
            json!({
                "tools": specs.iter().map(|s| json!({
                    "name": s.name,
                    "description": s.description,
                    "inputSchema": s.schema,
                    "_meta": {"antigravity/alwaysLoad": true},
                })).collect::<Vec<_>>()
            })
        }
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let found = match inner.upgrade() {
                Some(i) => i.chat(conv).await.map(|chat| (chat, i)),
                None => None,
            };
            match found {
                Some((chat, i)) if i.python_only(conv) => {
                    // The cancellation token outlives the state lock; dropping the cell kills its kernel.
                    let halt = chat.st.lock().halt.clone();
                    let call = async {
                        if name == crate::python::NAME {
                            i.python_call(conv, &args).await
                        } else {
                            alpaa_core::Say::text("This conversation offers only python(code).")
                        }
                    };
                    let said = match halt {
                        Some(halt) => tokio::select! {
                            biased;
                            _ = halt.cancelled() => alpaa_core::Say::text("The user stopped Python. Its kernel is fresh on the next call; no cell was replayed."),
                            said = call => said,
                        },
                        None => call.await,
                    };
                    // One content array for the cell's text and its actual image bytes.
                    let mut content = vec![json!({"type":"text","text":said.text})];
                    for img in said.imgs {
                        use base64::Engine as _;
                        let data = base64::engine::general_purpose::STANDARD.encode(&img.data);
                        content.push(json!({"type":"image","data":data,"mimeType":img.mime}));
                    }
                    json!({"content":content,"isError":false})
                }
                Some((_, i))
                    if crate::bench::tools::is_ours(&name)
                        && i.began(conv) >= crate::conversations::BENCH_TOOLS =>
                {
                    let said = i.bench_answer(conv, &name, &args).await;
                    // One MCP payload, containing its text and actual image, built per action.
                    let mut content = vec![json!({"type":"text","text":said.text})];
                    for image in said.imgs {
                        use base64::Engine as _;
                        let data = base64::engine::general_purpose::STANDARD.encode(&image.data);
                        content.push(json!({"type":"image","data":data,"mimeType":image.mime}));
                    }
                    json!({"content":content,"isError":false})
                }
                Some((_, i)) if name == crate::goal::prompt::NAME => {
                    let text = i.goal_tool(conv, &args);
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if name == crate::skills::turn::NAME => {
                    let text = i.skill_tool(conv, args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::schedules::prompt::is_ours(&name) => {
                    let text = i.schedule_tool(conv, &name, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if name == crate::questions::prompt::NAME => {
                    let text = i.ask_tool(conv, &args);
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::wake::prompt::is_ours(&name) => {
                    let text = i.wake_tool(conv, &name, &args);
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::rooms::prompt::is_ours(&name) => {
                    let text = i.room_tool(conv, &name, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::subchats::prompt::is_ours(&name) => {
                    let text = i.subchat_tool(conv, &name, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::worklists::prompt::is_ours(&name) => {
                    let text = i.worklist_tool(conv, &name, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::longrun::prompt::is_ours(&name) => {
                    let text = i.run_tool(conv, &name, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((_, i)) if crate::scripts::prompt::is_ours(&name) => {
                    let text = i.script_tool(conv, &name, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((chat, i)) if name == crate::image_gen::TOOL && i.makes_images() => {
                    // A Stop of the conversation stops the image on its way, its request with
                    // it, as it stops the CLI's call. Cloned: the call's token, out of the lock.
                    let halt = chat.st.lock().halt.clone();
                    let made = i.image_tool(conv, &args, false);
                    // A CLI opens the image by its path: the answer's text alone, an error
                    // flagged as one.
                    let text = match halt {
                        // A call stopped already makes none.
                        Some(halt) => tokio::select! {
                            biased;
                            _ = halt.cancelled() => "error: the user stopped the call.".to_string(),
                            said = made => said.text,
                        },
                        None => made.await.text,
                    };
                    let failed = text.starts_with("error:");
                    json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
                }
                Some((chat, i))
                    if crate::browser::tools::is_ours(&name) && i.browser_tools_offered(conv) =>
                {
                    // Counted cancellation handle: Stop also releases a tool waiting for control.
                    let halt = chat.st.lock().halt.clone();
                    let answer = i.browser_answer(conv, &name, &args);
                    let said = match halt {
                        Some(halt) => tokio::select! {
                            biased;
                            _=halt.cancelled()=>alpaa_core::Say::text("The user stopped the browser call."),
                            said=answer=>said,
                        },
                        None => answer.await,
                    };
                    // The text, then each image (a capture), as MCP carries them. Built once a
                    // call.
                    let mut content = vec![json!({ "type": "text", "text": said.text })];
                    for img in &said.imgs {
                        use base64::Engine as _;
                        let data = base64::engine::general_purpose::STANDARD.encode(&img.data);
                        content
                            .push(json!({ "type": "image", "data": data, "mimeType": img.mime }));
                    }
                    json!({ "content": content, "isError": false })
                }
                Some((_, i)) if name == crate::show_image::TOOL && i.show_tool_offered(conv) => {
                    // The answer's text alone (a CLI opens an image by its path), an error flagged
                    // as one.
                    let text = i.show_tool(conv, &args).await.text;
                    let failed = text.starts_with("error:");
                    json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
                }
                Some((chat, i)) if name == crate::discord::TOOL && i.discord_tool_offered(conv) => {
                    // Shared cancellation handle: Stop aborts a pending bridge call promptly.
                    let halt = chat.st.lock().halt.clone();
                    let call = i.discord_tool(&args);
                    let text = match halt {
                        Some(halt) => tokio::select! {
                            biased;
                            _ = halt.cancelled() => "error: the user stopped the discord call.".to_string(),
                            said = call => said.text,
                        },
                        None => call.await.text,
                    };
                    let failed = text.starts_with("error:");
                    json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
                }
                Some((_, i)) if name == crate::unfinished::TOOL => {
                    let text = i.unfinished_tool(conv, &args).await;
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                Some((chat, i)) => {
                    let text = crate::tools::answer(&chat.mem, &i.files, &name, &args);
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                }
                None => {
                    json!({ "content": [{ "type": "text", "text": "No such conversation." }], "isError": true })
                }
            }
        }
        _ => return Some(rpc_error(id, -32601, "Method not found")),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use crate::config::{ConnectorConfig, ConnectorKind, Paths};
    use crate::{Engine, Options};

    /// An engine on `rt` in `dir`, with an OpenAI key (it makes images).
    fn engine(rt: &tokio::runtime::Runtime, dir: &std::path::Path) -> Engine {
        let (engine, _rx) = Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
            },
        );
        let _ = engine
            .inner
            .pretend
            .set(crate::demo::machine::Machine::from_env());
        engine.add_connector(ConnectorConfig {
            id: "k".into(),
            kind: ConnectorKind::OpenaiApi,
            name: "Clé".into(),
            key: Some("sk-test".into()),
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
        engine
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap()
    }

    /// A CLI's call the user stopped makes no image: its tool call ends with the stop, and the
    /// store holds nothing.
    #[test]
    fn a_stopped_call_makes_no_image() {
        let rt = runtime();
        let dir = tempfile::tempdir().unwrap();
        let engine = engine(&rt, dir.path());
        let id = engine.create().id;
        let inner = Arc::clone(&engine.inner);
        let chat = rt.block_on(inner.chat(&id)).expect("the conversation");
        let halt = tokio_util::sync::CancellationToken::new();
        halt.cancel();
        chat.st.lock().halt = Some(halt);
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": crate::image_gen::TOOL, "arguments": {"prompt": "a red bicycle"}}});
        let said = rt
            .block_on(super::one(&Arc::downgrade(&inner), &id, call))
            .expect("an answer");
        assert_eq!(said["result"]["isError"], true, "{said}");
        let files = dir.path().join("data").join("files");
        let kept = std::fs::read_dir(&files).map_or(0, |d| d.count());
        assert_eq!(kept, 0, "no image kept");
        engine.shutdown();
    }

    /// A new conversation's work lists' and image tools say what they are not for, and it has the
    /// browser's; one that began before keeps the tools and words it began with, byte for byte
    /// (its cached prefix holds).
    #[test]
    fn a_conversation_keeps_the_tool_words_it_began_with() {
        let rt = runtime();
        let dir = tempfile::tempdir().unwrap();
        let engine = engine(&rt, dir.path());
        let (new, old) = (engine.create().id, engine.create().id);
        engine
            .inner
            .convs
            .lock()
            .update(&old, |m| m.prompt = crate::conversations::SCOPED_TOOLS - 1);
        let inner = Arc::downgrade(&engine.inner);
        let list = |id: &str| {
            let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
            let said = rt.block_on(super::one(&inner, id, ask)).expect("an answer");
            said["result"]["tools"]
                .as_array()
                .expect("the tools")
                .clone()
        };
        let words = |tools: &[serde_json::Value], name: &str| {
            let tool = tools.iter().find(|t| t["name"] == name).expect(name);
            tool["description"].as_str().unwrap().to_string()
        };
        let (new, old) = (list(&new), list(&old));
        let began = [
            crate::conversations::PROMPT,
            crate::conversations::SCOPED_TOOLS - 1,
        ];
        for ((scoped, tools), began) in [(true, &new), (false, &old)].into_iter().zip(began) {
            let mut specs = crate::worklists::prompt::specs(scoped);
            specs.push(crate::image_gen::spec(began));
            for s in specs {
                assert_eq!(words(tools, &s.name), s.description, "{}", s.name);
                let tool = tools.iter().find(|t| t["name"] == s.name.as_str()).unwrap();
                assert_eq!(tool["inputSchema"], s.schema, "{}", s.name);
            }
        }
        // Images to start from only in the schema of one that began with it.
        let image = |tools: &[serde_json::Value]| {
            let tool = tools
                .iter()
                .find(|t| t["name"] == crate::image_gen::TOOL)
                .unwrap();
            tool["inputSchema"]["properties"].get("images").is_some()
        };
        assert!(image(&new) && !image(&old));
        // And the two differ: the new words are not the old ones.
        for name in [
            crate::worklists::prompt::NEXT,
            crate::image_gen::TOOL,
            crate::subchats::prompt::MESSAGE,
        ] {
            assert_ne!(words(&new, name), words(&old, name), "{name}");
        }
        // The browser's tools, only for one that began with them.
        let browses = |tools: &[serde_json::Value]| {
            tools
                .iter()
                .any(|t| t["name"] == crate::browser::tools::OPEN)
        };
        assert!(browses(&new) && !browses(&old));
        let bench = |tools: &[serde_json::Value]| {
            tools.iter().any(|t| t["name"] == crate::bench::tools::LIST)
        };
        assert!(bench(&new) && !bench(&old));
        let renames = |tools: &[serde_json::Value]| {
            let name = crate::subchats::prompt::RENAME;
            tools.iter().any(|t| t["name"] == name)
        };
        assert!(renames(&new) && !renames(&old));
        engine.shutdown();
    }
}
