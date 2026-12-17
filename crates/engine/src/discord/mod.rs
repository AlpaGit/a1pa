//! Access to the user's Discord account (`discord` tool): lists servers, DMs, channels and
//! members, reads message history, runs full-text searches across any server or DM, sends
//! messages, and reads saved local Discord notes.
//!
//! Two local transports are supported with zero Discord credentials stored in a1pa:
//! 1. Sunbird reverse-bridge (`bridge.rs`) for Discord Phoenix (`127.0.0.1:47621`).
//! 2. Vencord loopback bridge (`<home>/Documents/discord-notes/bridge.json`) for Electron Discord.
//!
//! The tool is exposed only while at least one local Discord plugin bridge is actively connected.

use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use alpaa_core::{Say, ToolSpec};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::Inner;

pub mod bridge;
#[cfg(test)]
mod tests;

pub use bridge::Bridge;

/// The tool's name.
pub const TOOL: &str = "discord";

/// Subfolder under the user's home `Documents` where `bridge.json` and `notes/` live.
const NOTES_SUBDIR: &str = "discord-notes";
/// Maximum HTTP response body accepted from the Vencord bridge (2 MiB).
const MAX_BODY: usize = 2 << 20;
/// Maximum HTTP header line length (8 KiB).
const MAX_LINE: u64 = 8 << 10;
/// Timeout for one Vencord loopback request.
const TIMEOUT: Duration = Duration::from_secs(40);
/// Short loopback probe timeout to check whether the Vencord bridge is listening.
const PROBE_TIMEOUT: Duration = Duration::from_millis(60);

/// Local bridge descriptor written by the Vencord `DiscordNotes` plugin.
#[derive(Deserialize)]
struct BridgeInfo {
    url: String,
    secret: String,
}

/// Vencord bridge JSON response payload.
#[derive(Deserialize)]
struct BridgeReply {
    ok: bool,
    text: Option<String>,
    error: Option<String>,
}

/// The tool spec, fixed once per process list (`tools::kit`).
/// Allocated: owns its name, description and JSON schema once per kit.
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "Interact with the user's Discord account through the active local Discord plugin bridge (Sunbird on Discord Phoenix, or Vencord on Electron Discord). Use action='me' to see the user's account and the conversation currently open in Discord, 'guilds' to list servers, 'dms' to list recent DMs, 'channels' to list text channels and threads of a server, 'members' to find users/friends by name, 'read' to read messages from any channel or DM (limit up to 100, before, after, around), 'search_guild' or 'search_channel' for full-text search (query, author_id, channel_id, has, offset), 'send' to send a message to any channel or DM (content, optional reply_to message ID), and 'notes' to list or read saved local Discord notes.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["me", "guilds", "dms", "channels", "members", "read", "search_guild", "search_channel", "send", "notes"],
                    "description": "The Discord operation to run."
                },
                "guild_id": {
                    "type": "string",
                    "description": "Server ID (for channels, members, search_guild)."
                },
                "channel_id": {
                    "type": "string",
                    "description": "Channel or DM ID (for read, search_channel, send, or optional filter in search_guild)."
                },
                "query": {
                    "type": "string",
                    "description": "Search text (for search_guild, search_channel) or name filter (for members)."
                },
                "author_id": {
                    "type": "string",
                    "description": "Filter search results to one author user ID."
                },
                "has": {
                    "type": "string",
                    "description": "Optional Discord search filter: link, embed, file, image, video, sound."
                },
                "limit": {
                    "type": "integer",
                    "description": "Number of items or messages to return (read: 1 to 100, default 50)."
                },
                "before": {
                    "type": "string",
                    "description": "Message ID cursor to paginate older messages (for read)."
                },
                "after": {
                    "type": "string",
                    "description": "Message ID cursor to paginate newer messages (for read)."
                },
                "around": {
                    "type": "string",
                    "description": "Message ID to read surrounding context around (for read)."
                },
                "offset": {
                    "type": "integer",
                    "description": "Pagination offset for search_guild or search_channel (multiples of 25)."
                },
                "content": {
                    "type": "string",
                    "description": "Markdown message content to send (required for action='send')."
                },
                "reply_to": {
                    "type": "string",
                    "description": "Optional message ID to reply to (for action='send')."
                },
                "slug": {
                    "type": "string",
                    "description": "Saved note slug to read whole (for action='notes'; omit to list all notes)."
                }
            },
            "required": ["action"]
        }),
    }
}

impl Inner {
    /// Whether conversation `id`'s tools offer `discord`: one that began with it, and only while
    /// either the Sunbird (Discord Phoenix) plugin or the Vencord bridge is actively connected.
    pub(crate) fn discord_tool_offered(&self, id: &str) -> bool {
        if self.began(id) < crate::conversations::DISCORD_TOOL {
            return false;
        }
        if self.discord.connected() {
            return true;
        }
        let Some(home) = self.paths.home() else {
            return false;
        };
        bridge_active(&home.join("Documents").join(NOTES_SUBDIR))
    }

    /// Runs one `discord` tool call for conversation `id`.
    pub(crate) async fn discord_tool(&self, input: &Value) -> Say {
        let Some(home) = self.paths.home() else {
            return Say::text("error: could not locate user home directory.");
        };
        let root = home.join("Documents").join(NOTES_SUBDIR);
        Say::text(run_with_bridge(&self.discord, &root, input).await)
    }
}

/// Whether `<root>/bridge.json` exists, names a loopback port, and that port accepts a local TCP
/// connection (false immediately when `bridge.json` is absent or stale after a crash).
pub(crate) fn bridge_active(root: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(root.join("bridge.json")) else {
        return false;
    };
    let Ok(info) = serde_json::from_str::<BridgeInfo>(&raw) else {
        return false;
    };
    let Some(port) = loopback_port(&info.url) else {
        return false;
    };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    std::net::TcpStream::connect_timeout(&addr, PROBE_TIMEOUT).is_ok()
}

/// Runs one `discord` call, preferring the live Sunbird reverse-bridge when connected and falling
/// back to the Vencord loopback bridge (`bridge.json`).
pub(crate) async fn run_with_bridge(bridge: &Bridge, root: &Path, input: &Value) -> String {
    let action = input["action"].as_str().unwrap_or("").trim();
    match action {
        "notes" => {
            let slug = input["slug"].as_str().unwrap_or("").trim();
            read_local_notes(root, slug)
        }
        "me" | "guilds" | "dms" | "channels" | "members" | "read" | "search_guild"
        | "search_channel" | "send" => {
            let payload = bridge_payload(action, input);
            if bridge.connected() {
                return match bridge.call(payload).await {
                    Ok(text) => text,
                    // Allocated: error surfaced cleanly to the model.
                    Err(err) => format!("error: {err}"),
                };
            }
            query_vencord_bridge(root, &payload).await
        }
        "" => "error: missing required field 'action'. Valid actions: me, guilds, dms, channels, members, read, search_guild, search_channel, send, notes.".into(),
        other => {
            // Allocated: error message naming the unsupported action once per misuse.
            format!(
                "error: unknown action '{other}'. Valid actions: me, guilds, dms, channels, members, read, search_guild, search_channel, send, notes."
            )
        }
    }
}

/// Maps snake_case tool arguments into the bridge's camelCase JSON body.
fn bridge_payload(action: &str, input: &Value) -> Value {
    // Allocated: one small JSON object sent once to the local bridge.
    let mut obj = Map::with_capacity(10);
    obj.insert("action".into(), Value::String(action.into()));
    let str_fields = [
        ("guild_id", "guildId"),
        ("channel_id", "channelId"),
        ("query", "query"),
        ("author_id", "authorId"),
        ("has", "has"),
        ("before", "before"),
        ("after", "after"),
        ("around", "around"),
        ("content", "content"),
        ("reply_to", "replyTo"),
    ];
    for (src, dst) in str_fields {
        if let Some(val) = input[src].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            // Allocated: bridge payload owns its string fields until serialized.
            obj.insert(dst.into(), Value::String(val.into()));
        }
    }
    for key in ["limit", "offset"] {
        if let Some(n) = input[key].as_u64() {
            obj.insert(key.into(), Value::from(n));
        }
    }
    Value::Object(obj)
}

/// Lists or reads saved local Markdown notes from `<root>/notes/`.
fn read_local_notes(root: &Path, slug: &str) -> String {
    let dir = root.join("notes");
    if !dir.is_dir() {
        return "No local Discord notes saved yet.".into();
    }
    if !slug.is_empty() {
        // Allocated: sanitized filename stem once per call (prevents path traversal).
        let safe: String = slug
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if safe.is_empty() {
            return "error: invalid note slug.".into();
        }
        // Allocated: file path of the requested note.
        let path = dir.join(format!("{safe}.md"));
        return match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => {
                // Allocated: error naming the missing slug.
                format!("Note '{safe}' not found.")
            }
        };
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return "No local Discord notes saved yet.".into();
    };
    // Allocated: sorted list of note paths so output order is deterministic.
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
        .collect();
    paths.sort();
    if paths.is_empty() {
        return "No local Discord notes saved yet.".into();
    }
    // Allocated: output listing built once across all saved notes.
    let mut out = String::from("Saved Discord notes:\n");
    for path in paths {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
        let meta_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let title = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| s.lines().next().map(str::to_owned))
            .unwrap_or_default();
        let _ = writeln!(out, "- slug={stem} | {title} ({meta_len} bytes)");
    }
    out
}

/// Parses `http://127.0.0.1:<port>` strictly so this client never connects off loopback.
fn loopback_port(url: &str) -> Option<u16> {
    let rest = url.trim().strip_prefix("http://127.0.0.1:")?;
    let port_str = rest.split('/').next()?;
    port_str.parse::<u16>().ok().filter(|p| *p > 0)
}

/// Sends `payload` to the local Vencord bridge described by `<root>/bridge.json`.
async fn query_vencord_bridge(root: &Path, payload: &Value) -> String {
    let bridge_file = root.join("bridge.json");
    let raw = match std::fs::read_to_string(&bridge_file) {
        Ok(s) => s,
        Err(_) => {
            return "error: Discord bridge is not active (no Sunbird plugin connected and bridge.json not found). Open Discord Phoenix with Sunbird (a1pa-bridge) or Electron Discord with Vencord DiscordNotes.".into();
        }
    };
    let info: BridgeInfo = match serde_json::from_str(&raw) {
        Ok(i) => i,
        Err(e) => {
            // Allocated: parse error surfaced once.
            return format!("error: invalid bridge.json: {e}");
        }
    };
    let Some(port) = loopback_port(&info.url) else {
        return "error: bridge.json URL must be http://127.0.0.1:<port>.".into();
    };
    let body = match serde_json::to_vec(payload) {
        Ok(b) => b,
        Err(e) => {
            // Allocated: serialization error surfaced once.
            return format!("error: failed to serialize query: {e}");
        }
    };

    let res = tokio::time::timeout(TIMEOUT, http_post_loopback(port, &info.secret, &body)).await;
    let reply_bytes = match res {
        Ok(Ok((200, bytes))) => bytes,
        Ok(Ok((status, bytes))) => {
            let text = String::from_utf8_lossy(&bytes);
            // Allocated: HTTP error surfaced to the model.
            return format!("error: Discord bridge returned HTTP {status}: {text}");
        }
        Ok(Err(e)) => {
            // Allocated: connection error explaining how to recover.
            return format!(
                "error: could not reach Discord bridge on 127.0.0.1:{port} ({e}). Make sure Discord is running with the bridge plugin enabled."
            );
        }
        Err(_) => {
            return "error: Discord bridge timed out after 40s.".into();
        }
    };

    match serde_json::from_slice::<BridgeReply>(&reply_bytes) {
        Ok(reply) if reply.ok => reply.text.unwrap_or_default(),
        Ok(reply) => {
            let msg = reply
                .error
                .as_deref()
                .unwrap_or("Discord bridge returned an error.");
            // Allocated: bridge-reported error surfaced to the model.
            format!("error: {msg}")
        }
        Err(_) => String::from_utf8_lossy(&reply_bytes).into_owned(),
    }
}

/// Minimal HTTP/1.1 POST client to `127.0.0.1:<port>/query` using `tokio::net::TcpStream`
/// (avoids adding an HTTP client crate to `engine`).
async fn http_post_loopback(
    port: u16,
    secret: &str,
    body: &[u8],
) -> std::io::Result<(u16, Vec<u8>)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    // Allocated: HTTP/1.1 request header built once per call.
    let head = format!(
        "POST /query HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nX-Bridge-Secret: {secret}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;

    let mut reader = BufReader::new(stream);
    let status_line = read_line_limited(&mut reader).await?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid HTTP status line")
        })?;

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    loop {
        let line = read_line_limited(&mut reader).await?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().ok();
            } else if k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }

    let payload = if chunked {
        read_chunked(&mut reader).await?
    } else if let Some(len) = content_length {
        if len > MAX_BODY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "bridge response too large",
            ));
        }
        // Allocated: exact response buffer sized from Content-Length.
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).await?;
        buf
    } else {
        // Allocated: bounded read until EOF when no Content-Length was sent.
        let mut buf = Vec::new();
        reader.take(MAX_BODY as u64).read_to_end(&mut buf).await?;
        buf
    };

    Ok((status, payload))
}

async fn read_line_limited(reader: &mut BufReader<TcpStream>) -> std::io::Result<String> {
    // Allocated: one header line buffer, bounded by MAX_LINE.
    let mut buf = Vec::new();
    let n = reader.take(MAX_LINE).read_until(b'\n', &mut buf).await?;
    if n == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "unexpected EOF while reading HTTP header",
        ));
    }
    String::from_utf8(buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

async fn read_chunked(reader: &mut BufReader<TcpStream>) -> std::io::Result<Vec<u8>> {
    // Allocated: assembled chunked response body, capped at MAX_BODY.
    let mut out = Vec::new();
    loop {
        let size_line = read_line_limited(reader).await?;
        let hex = size_line.trim().split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex, 16).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid chunk size")
        })?;
        if size == 0 {
            break;
        }
        if out.len().saturating_add(size) > MAX_BODY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunked response too large",
            ));
        }
        let start = out.len();
        out.resize(start + size, 0);
        reader.read_exact(&mut out[start..]).await?;
        // Consume trailing CRLF after each chunk.
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).await?;
    }
    Ok(out)
}
