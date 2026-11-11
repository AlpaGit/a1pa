//! An editor that carries the IDE extension of Claude Code (VS Code and its forks, JetBrains),
//! as Claude Code's documentation describes it (code.claude.com, "VS Code", read 2026-11-09):
//! each activation writes `<port>.lock` in `~/.claude/ide/` (`$CLAUDE_CONFIG_DIR/ide/` when it
//! is set), with a fresh token, and its server on `127.0.0.1` takes only a connection that shows
//! it in the `X-Claude-Code-Ide-Authorization` header. What the lock file holds and what the
//! server answers, as the extension itself does it (version 2.1.311, read the same day): the
//! lock is `{pid, workspaceFolders, ideName, transport: "ws", authToken}`; the server speaks MCP
//! over the WebSocket, and its tool `getLatestSelection` answers the latest selection,
//! `{text, filePath, fileUrl, selection: {start, end, isEmpty}}` with lines from 0 (or
//! `{success: false}`), already cut by the user's settings (`attachSelection`,
//! `attachOpenFile`). It keeps one client at a time and closes the one before: a1pa stays only
//! for the read.

use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};

use super::{Range, Selection};

/// The header that carries the lock file's token.
const HEADER: &str = "x-claude-code-ide-authorization";

/// The MCP version a1pa asks for: the server answers with its own if it differs.
const MCP_VERSION: &str = "2025-06-18";

/// No size limit on what the editor sends: a selection as large as the user made it, in one
/// frame, escaped twice in JSON (tungstenite's defaults stop at 16 MiB a frame).
fn uncapped() -> tungstenite::protocol::WebSocketConfig {
    tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(None)
        .max_frame_size(None)
}

/// How long a connection may take: a live editor's server is taken by the system at once, while
/// a port nobody listens on any more (a lock left by an editor that crashed) is tried again for
/// about a second on Windows before it fails.
const CONNECT: Duration = Duration::from_millis(300);

/// An editor's lock file, read.
#[derive(Debug, PartialEq, Eq)]
pub struct Lock {
    pub port: u16,
    pub token: Option<String>,
    /// The folders open in it.
    pub roots: Vec<PathBuf>,
    /// Its name ("Visual Studio Code").
    pub editor: String,
    /// When the lock was written.
    pub at: SystemTime,
}

/// Why an editor gave no answer: nothing listens on its port (a lock left by an editor that
/// closed), it refused the token, or it did not answer in time.
#[derive(Debug, thiserror::Error)]
pub enum Gone {
    #[error("not listening: {0}")]
    Connect(#[from] io::Error),
    #[error("handshake: {0}")]
    Handshake(String),
    #[error("socket: {0}")]
    Socket(#[from] tungstenite::Error),
    #[error("not an answer: {0}")]
    Garbled(#[from] serde_json::Error),
}

/// Where lock files are written: under `$CLAUDE_CONFIG_DIR` when the editor runs with it set,
/// else under `~/.claude`. Both, when this process has it set (the editor may not).
pub fn lock_dirs() -> Vec<PathBuf> {
    // Allocated: two paths at most.
    let mut dirs = Vec::with_capacity(2);
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(dir).join("ide"));
    }
    if let Some(base) = directories::BaseDirs::new() {
        let home = base.home_dir().join(".claude").join("ide");
        if !dirs.contains(&home) {
            dirs.push(home);
        }
    }
    dirs
}

/// The lock file as the extension writes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LockFile {
    #[serde(default)]
    workspace_folders: Vec<String>,
    #[serde(default)]
    ide_name: Option<String>,
    #[serde(default)]
    transport: Option<String>,
    #[serde(default)]
    auth_token: Option<String>,
}

/// The editors that wrote a lock file in `dir`: those served over a WebSocket (an older
/// transport is left aside). A file that does not read is passed over.
pub fn locks(dir: &Path) -> Vec<Lock> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "lock") {
                return None;
            }
            let port: u16 = path
                .file_stem()?
                .to_str()?
                .parse()
                .ok()
                .filter(|p| *p > 0)?;
            // Allocated: the lock file's bytes, a few hundred, once per gesture.
            let bytes = std::fs::read(&path).ok()?;
            let file: LockFile = serde_json::from_slice(&bytes).ok()?;
            if file.transport.as_deref().is_some_and(|t| t != "ws") {
                return None;
            }
            let at = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some(Lock {
                port,
                token: file.auth_token,
                // Allocated: the editor's folders, kept for the ranking and the names.
                roots: file
                    .workspace_folders
                    .into_iter()
                    .map(PathBuf::from)
                    .collect(),
                // Its name, empty when it gives none (an older one): the line then says "the
                // editor" (`Miss::said`).
                editor: file
                    .ide_name
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_default(),
                at,
            })
        })
        .collect()
}

/// Asks the editor of `lock` what it has open, within `patience`, then leaves. None: it has no
/// file open, or its settings share none.
pub fn read(lock: &Lock, patience: Duration) -> Result<Option<Selection>, Gone> {
    let deadline = Instant::now() + patience;
    let addr = SocketAddr::from(([127, 0, 0, 1], lock.port));
    let stream = TcpStream::connect_timeout(&addr, patience.min(CONNECT))?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(left(deadline)))?;
    stream.set_write_timeout(Some(left(deadline)))?;
    // Allocated: the request's address and its header, once per gesture.
    let mut request = format!("ws://127.0.0.1:{}", lock.port).into_client_request()?;
    if let Some(token) = &lock.token {
        let value = tungstenite::http::HeaderValue::from_str(token)
            .map_err(|e| Gone::Handshake(e.to_string()))?;
        request.headers_mut().insert(HEADER, value);
    }
    let (mut ws, _) = tungstenite::client::client_with_config(request, stream, Some(uncapped()))
        .map_err(|e| Gone::Handshake(e.to_string()))?;
    let answer = talk(&mut ws, deadline);
    // Leaves at once: the extension keeps one client, and the user's own may want it back.
    let _ = ws.close(None);
    let _ = ws.flush();
    answer
}

/// What is left of `deadline`, never nothing (a socket's timeout of zero means none).
fn left(deadline: Instant) -> Duration {
    deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1))
}

/// The MCP exchange: `initialize`, then the tool. An extension without the tool still says the
/// latest selection on its own soon after a client connects (`selection_changed`), taken then.
fn talk(ws: &mut WebSocket<TcpStream>, deadline: Instant) -> Result<Option<Selection>, Gone> {
    send(
        ws,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "a1pa", "version": env!("CARGO_PKG_VERSION")},
            },
        }),
    )?;
    let mut pushed: Option<Value> = None;
    let mut no_tool = false;
    loop {
        ws.get_mut().set_read_timeout(Some(left(deadline)))?;
        let message = match ws.read() {
            Ok(m) => m,
            // Out of time with the tool refused and nothing said: nothing to share.
            Err(tungstenite::Error::Io(e))
                if no_tool
                    && matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
            {
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        let Message::Text(text) = message else {
            continue;
        };
        // Allocated: the message read, once per message of the exchange.
        let mut v: Value = serde_json::from_str(&text)?;
        if v.get("method").and_then(Value::as_str) == Some("selection_changed") {
            let params = v.get_mut("params").map(Value::take);
            if no_tool {
                return Ok(params.and_then(selection));
            }
            pushed = params;
            continue;
        }
        match v.get("id").and_then(Value::as_u64) {
            Some(1) => {
                send(
                    ws,
                    json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                )?;
                send(
                    ws,
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "tools/call",
                        "params": {"name": "getLatestSelection", "arguments": {}},
                    }),
                )?;
            }
            Some(2) => {
                // A tool that failed answers its error in words: taken as no tool.
                let failed = v.pointer("/result/isError").and_then(Value::as_bool) == Some(true);
                let said = v
                    .pointer("/result/content/0/text")
                    .and_then(Value::as_str)
                    .filter(|_| !failed);
                if let Some(said) = said {
                    return Ok(selection(serde_json::from_str(said)?));
                }
                if let Some(p) = pushed.take() {
                    return Ok(selection(p));
                }
                no_tool = true;
            }
            _ => {}
        }
    }
}

/// Sends `v` as one text frame. Allocated: its JSON, once per message.
fn send(ws: &mut WebSocket<TcpStream>, v: Value) -> Result<(), Gone> {
    ws.send(Message::text(v.to_string()))?;
    Ok(())
}

/// A selection as the extension says it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    #[serde(default)]
    success: Option<bool>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    file_path: String,
    #[serde(default)]
    selection: Option<Span>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Span {
    start: Point,
    end: Point,
    #[serde(default)]
    is_empty: bool,
}

#[derive(Deserialize)]
struct Point {
    line: u32,
    character: u32,
}

/// What `v` says is open, None when it says nothing is (or shares nothing).
pub(crate) fn selection(v: Value) -> Option<Selection> {
    let said: Said = serde_json::from_value(v).ok()?;
    if said.success == Some(false) || said.file_path.is_empty() {
        return None;
    }
    let ranges = match said.selection {
        Some(span) if !span.is_empty && !said.text.is_empty() => {
            let first = span.start.line.min(span.end.line);
            let mut last = span.start.line.max(span.end.line);
            // A selection that ends at the very start of a line stops on the line before it.
            if span.end.character == 0 && last > first && span.end.line == last {
                last -= 1;
            }
            vec![Range {
                first: first + 1,
                last: last + 1,
                text: said.text,
            }]
        }
        _ => Vec::new(),
    };
    Some(Selection {
        file: PathBuf::from(said.file_path),
        ranges,
    })
}
