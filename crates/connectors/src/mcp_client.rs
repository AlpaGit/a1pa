//! A client of the user's own MCP servers, for a1pa's own turns (an API's, a server's of the
//! user: docs/CONNECTORS.md §6.16); the CLIs and the agents keep their own. Two transports, as the
//! protocol defines them: a program on stdin and stdout, one JSON-RPC message per line; or
//! streamable HTTP, each request a POST answered by JSON or by an event stream. A server's
//! requests to the client (roots, sampling) are answered that the client offers none.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};

use crate::sse::Events;

/// The protocol version asked for; a server answers the one it speaks.
const VERSION: &str = "2025-06-18";
/// How long starting, the handshake and a listing may take.
pub const QUICK: Duration = Duration::from_secs(30);
/// How long a tool's call may take.
pub const LONG: Duration = Duration::from_secs(600);
/// A line from a server, at most: a tool's answer with its images is a few megabytes.
const LINE: usize = 32 << 20;

/// How to reach a server.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Spec {
    /// A program a1pa starts, spoken to on its standard input and output.
    Stdio {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        cwd: Option<PathBuf>,
    },
    /// An address spoken to over HTTP.
    Http {
        url: String,
        headers: BTreeMap<String, String>,
    },
}

/// A tool a server offers.
#[derive(Clone, Debug, PartialEq)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    /// Its input's JSON schema.
    pub schema: Value,
    /// The server says it changes nothing (`annotations.readOnlyHint`).
    pub read_only: bool,
}

/// What a call answered: its text, its images (their type and bytes), and whether the tool said
/// it failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub text: String,
    pub images: Vec<(String, Vec<u8>)>,
    pub failed: bool,
}

/// Why a server could not answer.
#[derive(Debug, thiserror::Error)]
pub enum McpError {
    #[error("{0} was not found")]
    Missing(String),
    #[error("it could not start: {0}")]
    Start(String),
    #[error("it closed the connection")]
    Gone,
    #[error("it did not answer in time")]
    Late,
    #[error("it answered an error: {0}")]
    Said(String),
    #[error("it answered what is no MCP: {0}")]
    Garbled(String),
    /// It forgot the session it named (an HTTP 404 to a request that carried it): a new
    /// greeting starts another.
    #[error("its session ended")]
    Expired,
    /// It asks for a sign-in (an HTTP 401 or 403) that a1pa cannot make for it.
    #[error("it asks for a sign-in a1pa cannot make for it yet ({0})")]
    SignIn(String),
}

impl McpError {
    /// The server or the way to it failed, not the request: started again at the next use.
    pub fn broken(&self) -> bool {
        !matches!(self, McpError::Said(_) | McpError::SignIn(_))
    }
}

/// A server spoken to: started, greeted, ready for listings and calls.
pub struct Session {
    link: Link,
    next: u64,
}

enum Link {
    Lines {
        /// The program, ended with all it started when the session goes (none for a stream
        /// given in a test).
        _child: Option<crate::platform::Owned>,
        write: Box<dyn AsyncWrite + Send + Unpin>,
        read: Box<dyn AsyncBufRead + Send + Unpin>,
    },
    Http {
        client: reqwest::Client,
        url: String,
        headers: BTreeMap<String, String>,
        /// The session the server named in its greeting, said back with each request.
        session: Option<String>,
        /// The protocol version agreed, said back with each request after the greeting.
        version: Option<String>,
    },
}

impl Session {
    /// Starts the server `spec` names, and greets it.
    pub async fn start(spec: &Spec) -> Result<Session, McpError> {
        let link = match spec {
            Spec::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                // A program given by a path relative to its folder is found there.
                let local = cwd.as_ref().map(|d| d.join(command)).filter(|p| {
                    p.is_file() && std::path::Path::new(command).components().count() > 1
                });
                let program = local
                    .or_else(|| crate::platform::program(command))
                    // Owned: the name said back.
                    .ok_or_else(|| McpError::Missing(command.clone()))?;
                let mut cmd = crate::platform::command(&program);
                cmd.args(args)
                    .envs(env)
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null());
                if let Some(dir) = cwd {
                    let ready = match tokio::fs::metadata(dir).await {
                        Ok(m) if m.is_dir() => true,
                        Ok(_) => {
                            tracing::warn!(
                                "mcp client: folder {} is not a directory; starting without current_dir",
                                dir.display()
                            );
                            false
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            match tokio::fs::create_dir_all(dir).await {
                                Ok(()) => {
                                    tracing::info!(
                                        "mcp client: created missing folder {}",
                                        dir.display()
                                    );
                                    true
                                }
                                Err(e) => {
                                    tracing::warn!(
                                        "mcp client: could not create folder {} ({e}); starting without current_dir",
                                        dir.display()
                                    );
                                    false
                                }
                            }
                        }
                        Err(e) => {
                            tracing::warn!(
                                "mcp client: could not access folder {} ({e}); starting without current_dir",
                                dir.display()
                            );
                            false
                        }
                    };
                    if ready {
                        // Git takes long paths in a working copy deep in the data folder.
                        cmd.envs(crate::platform::deep_env(dir)).current_dir(dir);
                    }
                }
                let mut child = cmd.spawn().map_err(|e| McpError::Start(e.to_string()))?;
                crate::platform::guard(&child);
                let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                    return Err(McpError::Start("no pipe to it".into()));
                };
                Link::Lines {
                    _child: Some(crate::platform::Owned::new(child)),
                    // Boxed: the program's pipes and a test's streams are spoken to alike.
                    write: Box::new(stdin),
                    read: Box::new(BufReader::new(stdout)),
                }
            }
            Spec::Http { url, headers } => Link::Http {
                client: reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(15))
                    .build()
                    .map_err(|e| McpError::Start(e.to_string()))?,
                // Copied: the session keeps its address and headers for each request.
                url: url.clone(),
                headers: headers.clone(),
                session: None,
                version: None,
            },
        };
        Session::greet(link).await
    }

    /// A session over streams already open (a test's server).
    #[cfg(test)]
    pub async fn over(
        read: impl AsyncBufRead + Send + Unpin + 'static,
        write: impl AsyncWrite + Send + Unpin + 'static,
    ) -> Result<Session, McpError> {
        let link = Link::Lines {
            _child: None,
            // Boxed: as a program's pipes are.
            write: Box::new(write),
            read: Box::new(read),
        };
        Session::greet(link).await
    }

    async fn greet(link: Link) -> Result<Session, McpError> {
        let mut s = Session { link, next: 1 };
        let params = json!({
            "protocolVersion": VERSION,
            "capabilities": {},
            "clientInfo": { "name": "a1pa", "version": env!("CARGO_PKG_VERSION") },
        });
        let said = s.request("initialize", params, QUICK).await?;
        if let Link::Http { version, .. } = &mut s.link {
            *version = said["protocolVersion"].as_str().map(str::to_string);
        }
        s.notify("notifications/initialized").await?;
        Ok(s)
    }

    /// Every tool the server offers, page after page.
    pub async fn tools(&mut self) -> Result<Vec<McpTool>, McpError> {
        // Allocated: the tools, kept by the caller for the session's life.
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        // A hundred pages at most: a server that never ends its list ends here.
        for _ in 0..100 {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let page = self.request("tools/list", params, QUICK).await?;
            for t in page["tools"].as_array().into_iter().flatten() {
                let Some(name) = t["name"].as_str() else {
                    continue;
                };
                out.push(McpTool {
                    // Copied out of the answer: the tool's own words.
                    name: name.to_string(),
                    description: t["description"].as_str().unwrap_or("").to_string(),
                    schema: t
                        .get("inputSchema")
                        .cloned()
                        .unwrap_or_else(|| json!({ "type": "object" })),
                    read_only: t["annotations"]["readOnlyHint"].as_bool() == Some(true),
                });
            }
            cursor = page["nextCursor"].as_str().map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// Calls tool `name` with `arguments`.
    pub async fn call(&mut self, name: &str, arguments: Value) -> Result<Answer, McpError> {
        let params = json!({ "name": name, "arguments": arguments });
        let said = self.request("tools/call", params, LONG).await?;
        let mut answer = Answer {
            failed: said["isError"].as_bool() == Some(true),
            ..Answer::default()
        };
        // Allocated: the answer's parts, joined into its text.
        let mut texts: Vec<String> = Vec::new();
        for part in said["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("text") => texts.extend(part["text"].as_str().map(str::to_string)),
                Some("image") => {
                    use base64::Engine;
                    let data = part["data"].as_str().unwrap_or("");
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) {
                        let mime = part["mimeType"].as_str().unwrap_or("image/png");
                        answer.images.push((mime.to_string(), bytes));
                    }
                }
                Some("resource") => {
                    texts.extend(part["resource"]["text"].as_str().map(str::to_string))
                }
                Some("resource_link") => texts.extend(part["uri"].as_str().map(str::to_string)),
                _ => {}
            }
        }
        // A tool that only answered structured content: its JSON.
        if texts.is_empty()
            && let Some(data) = said.get("structuredContent")
        {
            texts.push(data.to_string());
        }
        answer.text = texts.join("\n\n");
        Ok(answer)
    }

    async fn request(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> Result<Value, McpError> {
        let id = self.next;
        self.next += 1;
        // Allocated: the request, sent once.
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = tokio::time::timeout(limit, self.exchange(msg, Some(id)))
            .await
            .map_err(|_| McpError::Late)??;
        let Some(answer) = answer else {
            return Err(McpError::Gone);
        };
        if let Some(e) = answer.get("error") {
            let said = e["message"].as_str().unwrap_or("an error");
            return Err(McpError::Said(said.to_string()));
        }
        Ok(answer.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn notify(&mut self, method: &str) -> Result<(), McpError> {
        let msg = json!({ "jsonrpc": "2.0", "method": method });
        tokio::time::timeout(QUICK, self.exchange(msg, None))
            .await
            .map_err(|_| McpError::Late)??;
        Ok(())
    }

    /// Sends `msg`; for a request (`id`), reads up to its answer.
    async fn exchange(&mut self, msg: Value, id: Option<u64>) -> Result<Option<Value>, McpError> {
        match &mut self.link {
            Link::Lines { write, read, .. } => {
                send_line(write, &msg).await?;
                let Some(id) = id else {
                    return Ok(None);
                };
                // Allocated: the line being read, a buffer for the session's answers.
                let mut line = String::new();
                loop {
                    line.clear();
                    let n = read
                        .read_line(&mut line)
                        .await
                        .map_err(|_| McpError::Gone)?;
                    if n == 0 {
                        return Err(McpError::Gone);
                    }
                    if line.len() > LINE {
                        return Err(McpError::Garbled("a line too long".into()));
                    }
                    // A line that is no JSON (a server printing to its output): passed over.
                    let Ok(got) = serde_json::from_str::<Value>(line.trim()) else {
                        continue;
                    };
                    if let Some(reply) = answer_server(&got) {
                        send_line(write, &reply).await?;
                        continue;
                    }
                    if got["id"].as_u64() == Some(id) {
                        return Ok(Some(got));
                    }
                }
            }
            Link::Http {
                client,
                url,
                headers,
                session,
                version,
            } => {
                let mut req = client
                    .post(url.as_str())
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json, text/event-stream")
                    .body(msg.to_string());
                for (k, v) in headers.iter() {
                    req = req.header(k.as_str(), v.as_str());
                }
                if let Some(s) = session.as_deref() {
                    req = req.header("Mcp-Session-Id", s);
                }
                if let Some(v) = version.as_deref() {
                    req = req.header("MCP-Protocol-Version", v);
                }
                // Its words without the address (a key in it stays out of the journal).
                let resp = req
                    .send()
                    .await
                    .map_err(|e| McpError::Start(e.without_url().to_string()))?;
                if let Some(s) = resp
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|v| v.to_str().ok())
                {
                    // Owned: the session's name, said back with each request.
                    *session = Some(s.to_string());
                }
                let status = resp.status();
                if status == reqwest::StatusCode::NOT_FOUND && session.is_some() {
                    return Err(McpError::Expired);
                }
                if matches!(status.as_u16(), 401 | 403) {
                    return Err(McpError::SignIn(status.to_string()));
                }
                if !status.is_success() {
                    // Allocated: what the server said, a few hundred characters kept of it.
                    let text = resp.text().await.unwrap_or_default();
                    let said = text.trim();
                    return Err(McpError::Said(match said.is_empty() {
                        true => status.to_string(),
                        false => {
                            format!("{status}: {}", said.chars().take(300).collect::<String>())
                        }
                    }));
                }
                let Some(id) = id else {
                    return Ok(None);
                };
                let stream = resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|t| t.starts_with("text/event-stream"));
                if !stream {
                    let body = resp.bytes().await.map_err(|_| McpError::Gone)?;
                    let got: Value = serde_json::from_slice(&body)
                        .map_err(|e| McpError::Garbled(e.to_string()))?;
                    return Ok(pick(got, id));
                }
                use futures::StreamExt;
                let mut events = Events::default();
                let mut bytes = resp.bytes_stream();
                while let Some(chunk) = bytes.next().await {
                    let chunk = chunk.map_err(|_| McpError::Gone)?;
                    for data in events.push(&chunk) {
                        if let Some(got) = serde_json::from_str::<Value>(&data)
                            .ok()
                            .and_then(|v| pick(v, id))
                        {
                            return Ok(Some(got));
                        }
                    }
                }
                Ok(events.finish().into_iter().find_map(|d| {
                    serde_json::from_str::<Value>(&d)
                        .ok()
                        .and_then(|v| pick(v, id))
                }))
            }
        }
    }
}

async fn send_line(
    write: &mut Box<dyn AsyncWrite + Send + Unpin>,
    msg: &Value,
) -> Result<(), McpError> {
    // Allocated: the message's line, written whole.
    let mut line = msg.to_string();
    line.push('\n');
    write
        .write_all(line.as_bytes())
        .await
        .map_err(|_| McpError::Gone)?;
    write.flush().await.map_err(|_| McpError::Gone)
}

/// The answer to `id` in what a server sent (a message, or a batch of them).
fn pick(got: Value, id: u64) -> Option<Value> {
    match got {
        Value::Array(all) => all.into_iter().find(|m| m["id"].as_u64() == Some(id)),
        m if m["id"].as_u64() == Some(id) && m.get("method").is_none() => Some(m),
        _ => None,
    }
}

/// What a client answers a server's own request: a ping is answered, anything else is said
/// unknown (a1pa offers no roots, sampling or forms to its servers). None: no request.
fn answer_server(got: &Value) -> Option<Value> {
    let method = got.get("method")?.as_str()?;
    let id = got.get("id")?;
    Some(match method {
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": "not offered by this client" },
        }),
    })
}

#[cfg(test)]
mod tests;
