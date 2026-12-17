//! Loopback reverse-bridge server for the Sunbird plugin running inside Discord Phoenix.
//!
//! Because Sunbird's QuickJS sandbox provides `phoenix.fetch` (HTTP client) without a listening
//! socket, a1pa listens on `127.0.0.1:47621` (loopback only, rejecting non-loopback `Host` and
//! foreign `Origin` headers). The Sunbird plugin long-polls `GET /poll` and posts JSON results to
//! `POST /reply`. Presence of a recent `/poll` is also the live liveness signal used to expose or
//! hide the `discord` tool.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, oneshot};

use crate::Inner;

/// Default loopback port polled by `sunbird-a1pa-bridge.js`.
pub const DEFAULT_PORT: u16 = 47621;
/// How long `GET /poll` waits for a pending tool call before replying `204 No Content`
/// (kept well below Sunbird's 15s `TIMEOUT_MS`).
const POLL_WAIT: Duration = Duration::from_secs(8);
/// Window during which a recent `/poll` counts the Sunbird plugin as actively connected.
const ALIVE_WINDOW: Duration = Duration::from_secs(20);
/// Maximum time a tool call waits for Sunbird to return its reply.
const CALL_TIMEOUT: Duration = Duration::from_secs(40);
/// Maximum HTTP line length accepted on the bridge socket.
const MAX_LINE: u64 = 8 << 10;
/// Maximum HTTP headers per request.
const MAX_HEADERS: usize = 64;
/// Maximum HTTP body accepted on `POST /reply` (2 MiB).
const MAX_BODY: usize = 2 << 20;
/// Idle timeout for one TCP connection.
const IDLE: Duration = Duration::from_secs(30);

struct PendingCall {
    id: String,
    payload: Value,
    tx: oneshot::Sender<Result<String, String>>,
}

#[derive(Default)]
struct State {
    last_seen: Option<Instant>,
    queue: VecDeque<PendingCall>,
    in_flight: HashMap<String, oneshot::Sender<Result<String, String>>>,
}

#[derive(Deserialize)]
struct ReplyBody {
    id: String,
    ok: bool,
    text: Option<String>,
    error: Option<String>,
}

/// Shared runtime state of the local Sunbird reverse-bridge.
pub struct Bridge {
    // Shared across tokio listener tasks and tool calls.
    state: Arc<Mutex<State>>,
    // Wakes a waiting `/poll` handler as soon as a tool call is enqueued.
    notify: Arc<Notify>,
    seq: AtomicU64,
}

impl Default for Bridge {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(State::default())),
            notify: Arc::new(Notify::new()),
            seq: AtomicU64::new(1),
        }
    }
}

impl Bridge {
    /// Starts the loopback listener on `DEFAULT_PORT` for real user runs.
    pub(crate) fn start(inner: &Arc<Inner>) {
        let _ = Self::start_on(inner, DEFAULT_PORT);
    }

    /// Binds `127.0.0.1:<port>` and spawns the accept loop; returns the bound port.
    pub(crate) fn start_on(inner: &Arc<Inner>, port: u16) -> Option<u16> {
        let bound = std::net::TcpListener::bind(("127.0.0.1", port)).and_then(|l| {
            l.set_nonblocking(true)?;
            let actual = l.local_addr()?.port();
            Ok((l, actual))
        });
        let (std_listener, actual_port) = match bound {
            Ok(pair) => pair,
            Err(e) => {
                tracing::debug!("discord bridge could not bind 127.0.0.1:{port}: {e}");
                return None;
            }
        };
        let weak = Arc::downgrade(inner);
        inner.rt.spawn(async move {
            match TcpListener::from_std(std_listener) {
                Ok(listener) => accept_loop(listener, weak).await,
                Err(e) => tracing::debug!("discord bridge listener error: {e}"),
            }
        });
        Some(actual_port)
    }

    /// Whether the Sunbird plugin polled within `ALIVE_WINDOW`.
    pub(crate) fn connected(&self) -> bool {
        self.state
            .lock()
            .last_seen
            .is_some_and(|t| t.elapsed() < ALIVE_WINDOW)
    }

    /// Sends one query payload through the connected Sunbird plugin and awaits its reply.
    pub(crate) async fn call(&self, payload: Value) -> Result<String, String> {
        if !self.connected() {
            return Err("Sunbird Discord bridge is not connected.".into());
        }
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        // Allocated: short unique request id shared with the plugin's JSON reply.
        let id = format!("sb-{seq}");
        let (tx, rx) = oneshot::channel();
        {
            let mut st = self.state.lock();
            st.queue.push_back(PendingCall {
                // Cloned: id kept in queue and needed below to clean up on timeout.
                id: id.clone(),
                payload,
                tx,
            });
        }
        self.notify.notify_one();

        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err("Discord bridge dropped the pending request.".into()),
            Err(_) => {
                let mut st = self.state.lock();
                st.queue.retain(|item| item.id != id);
                st.in_flight.remove(&id);
                Err("Discord bridge timed out waiting for Sunbird reply.".into())
            }
        }
    }

    fn note_seen(&self) {
        self.state.lock().last_seen = Some(Instant::now());
    }

    fn take_pending(&self) -> Option<(String, Value)> {
        let mut st = self.state.lock();
        let next = st.queue.pop_front()?;
        // Cloned: stored as map key while also sent to Sunbird in the JSON response.
        st.in_flight.insert(next.id.clone(), next.tx);
        Some((next.id, next.payload))
    }

    fn finish_reply(&self, reply: ReplyBody) -> bool {
        let sender = self.state.lock().in_flight.remove(&reply.id);
        let Some(tx) = sender else {
            return false;
        };
        let outcome = if reply.ok {
            Ok(reply.text.unwrap_or_default())
        } else {
            Err(reply
                .error
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Discord plugin returned an error.".into()))
        };
        let _ = tx.send(outcome);
        true
    }
}

async fn accept_loop(listener: TcpListener, inner: Weak<Inner>) {
    loop {
        if inner.strong_count() == 0 {
            return;
        }
        match tokio::time::timeout(Duration::from_secs(2), listener.accept()).await {
            Ok(Ok((stream, _))) => {
                // Shared Weak handle per connection; never keeps Inner alive past shutdown.
                let weak = Weak::clone(&inner);
                tokio::spawn(async move {
                    if let Err(e) = serve_connection(stream, weak).await {
                        tracing::debug!("discord bridge connection closed: {e}");
                    }
                });
            }
            Ok(Err(e)) => {
                tracing::debug!("discord bridge accept error: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(_) => {}
        }
    }
}

async fn serve_connection(stream: TcpStream, inner: Weak<Inner>) -> std::io::Result<()> {
    let port = stream.local_addr()?.port();
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let req = match tokio::time::timeout(IDLE, read_request(&mut reader, port)).await {
        Ok(r) => r?,
        Err(_) => return Ok(()),
    };
    let Some(req) = req else {
        return Ok(());
    };
    let (status, body) = match req {
        Err(code) => (code, Vec::new()),
        Ok((method, path, body_bytes)) => {
            let Some(engine) = inner.upgrade() else {
                return Ok(());
            };
            handle_http(&engine.discord, &method, &path, &body_bytes).await
        }
    };

    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Method Not Allowed",
    };
    // Allocated: HTTP response head built once per request.
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    write.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        write.write_all(&body).await?;
    }
    write.flush().await
}

async fn handle_http(bridge: &Bridge, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
    match (method, path) {
        ("GET", "/poll") => {
            bridge.note_seen();
            if let Some((id, payload)) = bridge.take_pending() {
                let json_bytes = serde_json::to_vec(&json!({ "id": id, "payload": payload }))
                    .unwrap_or_default();
                return (200, json_bytes);
            }
            let notified = bridge.notify.notified();
            let _ = tokio::time::timeout(POLL_WAIT, notified).await;
            bridge.note_seen();
            if let Some((id, payload)) = bridge.take_pending() {
                let json_bytes = serde_json::to_vec(&json!({ "id": id, "payload": payload }))
                    .unwrap_or_default();
                return (200, json_bytes);
            }
            (204, Vec::new())
        }
        ("POST", "/reply") => {
            bridge.note_seen();
            match serde_json::from_slice::<ReplyBody>(body) {
                Ok(reply) => {
                    let matched = bridge.finish_reply(reply);
                    let resp = serde_json::to_vec(&json!({ "ok": matched })).unwrap_or_default();
                    (200, resp)
                }
                Err(_) => (400, b"{\"ok\":false}".to_vec()),
            }
        }
        ("GET", "/health") => (200, b"{\"ok\":true}".to_vec()),
        (_, "/poll" | "/reply" | "/health") => (405, Vec::new()),
        _ => (404, Vec::new()),
    }
}

async fn read_line<R: AsyncBufRead + Unpin>(read: &mut R) -> std::io::Result<Option<String>> {
    // Allocated: single bounded header line buffer.
    let mut buf = Vec::new();
    let n = (&mut *read)
        .take(MAX_LINE)
        .read_until(b'\n', &mut buf)
        .await?;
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

fn is_loopback_host(host: &str, port: u16) -> bool {
    let Some((name, at)) = host.rsplit_once(':') else {
        return false;
    };
    at.parse::<u16>() == Ok(port)
        && (name == "127.0.0.1" || name == "[::1]" || name.eq_ignore_ascii_case("localhost"))
}

async fn read_request<R: AsyncBufRead + Unpin>(
    read: &mut R,
    port: u16,
) -> std::io::Result<Option<Result<(String, String, Vec<u8>), u16>>> {
    let Some(first) = read_line(read).await? else {
        return Ok(None);
    };
    let mut parts = first.split_whitespace();
    // Allocated: method and path survive the first line's borrow.
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut length = 0usize;
    let mut headers = 0usize;
    let mut host_ok = false;
    let mut foreign_origin = false;
    loop {
        let Some(h) = read_line(read).await? else {
            return Ok(None);
        };
        let trimmed = h.trim_end();
        if trimmed.is_empty() {
            break;
        }
        headers += 1;
        if headers > MAX_HEADERS {
            return Ok(Some(Err(431)));
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        if k.eq_ignore_ascii_case("content-length") {
            match v.trim().parse::<usize>() {
                Ok(n) if n <= MAX_BODY => length = n,
                Ok(_) => return Ok(Some(Err(413))),
                Err(_) => return Ok(Some(Err(400))),
            }
        } else if k.eq_ignore_ascii_case("host") {
            host_ok = is_loopback_host(v.trim(), port);
        } else if k.eq_ignore_ascii_case("origin") {
            foreign_origin = true;
        }
    }
    if !host_ok || foreign_origin {
        return Ok(Some(Err(403)));
    }
    // Allocated: exact request body sized from validated Content-Length.
    let mut body = vec![0u8; length];
    if length > 0 {
        read.read_exact(&mut body).await?;
    }
    Ok(Some(Ok((method, path, body))))
}
