//! OpenCode's server, faked on this machine: its health, providers and agents read; a turn
//! opened with the mode's permissions, its reply streamed by deltas, a tool run after a1pa
//! answered its permission, its usage counted, its end on the session gone idle.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use alpaa_connectors::{AcpConfig, OpenCodeAgent, read_opencode};
use alpaa_core::{
    Approval, Ask, Block, BoxFuture, Decision, End, Event, Kind, Mode, Pick, Provider, Say, Stop,
    ToolHost, ToolSpec, Work,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

/// What the fake server was asked, and where its event stream is.
#[derive(Default)]
struct Seen {
    requests: Vec<(String, String, Value)>,
    stream: Option<UnboundedSender<Value>>,
}

async fn read_request(socket: &mut TcpStream) -> Option<(String, String, String, Value)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let length: usize = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse().unwrap_or(0))
        })
        .unwrap_or(0);
    while buf.len() < end + length {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let mut first = head.lines().next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.split('?').next()?.to_string();
    let body = serde_json::from_slice(&buf[end..]).unwrap_or(Value::Null);
    Some((method, path, head, body))
}

async fn reply(socket: &mut TcpStream, status: u16, body: &Value) {
    let text = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let head = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        text.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(text.as_bytes()).await;
}

fn ev(kind: &str, properties: Value) -> Value {
    json!({"type": kind, "properties": properties})
}

/// The events of a turn on session `ses_1`: a part, its text by deltas, a tool when the prompt
/// asks for one, a step's usage, then idle. The tool waits on a1pa's answer when the session asks.
fn turn(text: &str, asks: bool) -> (Vec<Value>, Vec<Value>) {
    let s = "ses_1";
    let mut before = vec![
        ev(
            "session.status",
            json!({"sessionID": s, "status": {"type": "busy"}}),
        ),
        ev(
            "message.updated",
            json!({"info": {"id": "u1", "sessionID": s, "role": "user"}}),
        ),
        ev(
            "message.part.updated",
            json!({"part": {"id": "pu", "messageID": "u1", "sessionID": s, "type": "text", "text": text}}),
        ),
        ev(
            "message.updated",
            json!({"info": {"id": "a1", "sessionID": s, "role": "assistant", "parentID": "u1"}}),
        ),
        ev(
            "message.part.updated",
            json!({"part": {"id": "p1", "messageID": "a1", "sessionID": s, "type": "text", "text": ""}}),
        ),
        ev(
            "message.part.delta",
            json!({"sessionID": s, "messageID": "a1", "partID": "p1", "field": "text", "delta": "Let me "}),
        ),
        ev(
            "message.part.delta",
            json!({"sessionID": s, "messageID": "a1", "partID": "p1", "field": "text", "delta": "look."}),
        ),
        // Another session's event, on the same stream: not ours.
        ev(
            "message.part.delta",
            json!({"sessionID": "ses_other", "messageID": "a1", "partID": "p1", "field": "text", "delta": "NOT OURS"}),
        ),
    ];
    let mut after = Vec::new();
    if text.contains("run bash") {
        if asks {
            before.push(ev("permission.asked", json!({"id": "per_1", "sessionID": s, "permission": "bash", "patterns": ["ls"], "tool": {"messageID": "a1", "callID": "c1"}})));
        }
        after.push(ev("message.part.updated", json!({"part": {"id": "t1", "messageID": "a1", "sessionID": s, "type": "tool", "tool": "bash", "callID": "c1", "state": {"status": "completed", "input": {"command": "ls"}, "output": "a.rs", "title": "ls"}}})));
    }
    after.push(ev("message.part.updated", json!({"part": {"id": "p2", "messageID": "a1", "sessionID": s, "type": "text", "text": "Done."}})));
    after.push(ev("message.part.updated", json!({"part": {"id": "f1", "messageID": "a1", "sessionID": s, "type": "step-finish", "tokens": {"input": 10, "output": 4, "reasoning": 1, "cache": {"read": 3, "write": 2}}}})));
    after.push(ev(
        "session.status",
        json!({"sessionID": s, "status": {"type": "idle"}}),
    ));
    (before, after)
}

/// A fake OpenCode server; `password`: the one it asks for.
async fn serve(password: Option<&'static str>) -> (String, Arc<Mutex<Seen>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let shared = Arc::clone(&seen);
    // What waits on a permission's answer.
    let waiting: Arc<Mutex<Vec<Value>>> = Arc::default();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let seen = Arc::clone(&shared);
            let waiting = Arc::clone(&waiting);
            tokio::spawn(async move {
                let Some((method, path, head, body)) = read_request(&mut socket).await else {
                    return;
                };
                if let Some(p) = password {
                    use base64::Engine as _;
                    let token =
                        base64::engine::general_purpose::STANDARD.encode(format!("opencode:{p}"));
                    if !head.to_ascii_lowercase().contains(&format!(
                        "authorization: basic {}",
                        token.to_ascii_lowercase()
                    )) {
                        reply(&mut socket, 401, &Value::Null).await;
                        return;
                    }
                }
                seen.lock()
                    .unwrap()
                    .requests
                    .push((method.clone(), path.clone(), body.clone()));
                let send = |events: Vec<Value>| {
                    if let Some(tx) = &seen.lock().unwrap().stream {
                        for e in events {
                            let _ = tx.send(e);
                        }
                    }
                };
                match (method.as_str(), path.as_str()) {
                    ("GET", "/global/health") => reply(&mut socket, 200, &json!({"healthy": true, "version": "1.14.20"})).await,
                    ("GET", "/provider") => reply(&mut socket, 200, &json!({"connected": ["anthropic"],
                        "default": {"anthropic": "sonnet"}, "all": [{"id": "anthropic", "models":
                        {"sonnet": {"name": "Sonnet", "variants": {"high": {}}}}}]})).await,
                    ("GET", "/agent") => reply(&mut socket, 200, &json!([{"name": "build", "mode": "primary"}, {"name": "plan", "mode": "primary"}])).await,
                    ("GET", "/event") => {
                        let (tx, mut rx) = unbounded_channel::<Value>();
                        seen.lock().unwrap().stream = Some(tx);
                        let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n";
                        let _ = socket.write_all(head.as_bytes()).await;
                        let first = ev("server.connected", json!({}));
                        let _ = socket.write_all(format!("data: {first}\n\n").as_bytes()).await;
                        while let Some(e) = rx.recv().await {
                            if socket.write_all(format!("data: {e}\n\n").as_bytes()).await.is_err() {
                                return;
                            }
                        }
                    }
                    ("POST", "/session") => reply(&mut socket, 200, &json!({"id": "ses_1"})).await,
                    ("POST", "/session/ses_1/prompt_async") => {
                        reply(&mut socket, 204, &Value::Null).await;
                        let text = body["parts"][0]["text"].as_str().unwrap_or_default().to_string();
                        // A session that takes the prompt and never says a word more.
                        if text.contains("hang") {
                            return;
                        }
                        let full = seen.lock().unwrap().requests.iter().any(|(_, p, b)| {
                            p == "/session" && b["permission"][0]["action"] == "allow"
                        });
                        let (before, after) = turn(&text, !full);
                        send(before);
                        if text.contains("run bash") && !full {
                            *waiting.lock().unwrap() = after;
                        } else {
                            send(after);
                        }
                    }
                    ("POST", p) if p.starts_with("/permission/") => {
                        reply(&mut socket, 200, &json!(true)).await;
                        let after = std::mem::take(&mut *waiting.lock().unwrap());
                        send(after);
                    }
                    _ => reply(&mut socket, 404, &json!({"name": "NotFoundError"})).await,
                }
            });
        }
    });
    (url, seen)
}

fn server(url: &str, password: Option<&str>) -> AcpConfig {
    AcpConfig {
        name: "OpenCode".into(),
        command: url.into(),
        args: Vec::new(),
        env: password
            .map(|p| vec![("OPENCODE_SERVER_PASSWORD".to_string(), p.to_string())])
            .unwrap_or_default(),
        images: false,
    }
}

struct Host {
    work: Option<Work>,
    asked: Mutex<Vec<Approval>>,
}

impl ToolHost for Host {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }
    fn call(&self, _name: String, _input: Value) -> BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused") })
    }
    fn work(&self) -> Option<Work> {
        self.work.clone()
    }
    fn approve(&self, approval: Approval) -> BoxFuture<'static, Decision> {
        self.asked.lock().unwrap().push(approval);
        Box::pin(async { Decision::Allow })
    }
}

async fn call(p: &dyn Provider, text: &str, host: Arc<Host>) -> (End, Vec<Event>) {
    call_until(p, text, host, CancellationToken::new()).await
}

async fn call_until(
    p: &dyn Provider,
    text: &str,
    host: Arc<Host>,
    stop: CancellationToken,
) -> (End, Vec<Event>) {
    let ask = Ask {
        pick: Pick {
            connector: "opencode".into(),
            model: "anthropic/sonnet".into(),
            effort: Some("high".into()),
            speed: None,
        },
        system: "You are a1pa.".into(),
        blocks: vec![Block::new("view ", true), Block::new(text, true)],
        imgs: Vec::new(),
        tools: Some(host as Arc<dyn ToolHost>),
        foreground: true,
    };
    let (tx, mut rx) = unbounded_channel();
    let (_in_tx, in_rx) = unbounded_channel();
    let end = tokio::time::timeout(Duration::from_secs(10), p.call(ask, tx, in_rx, stop))
        .await
        .expect("the call ends");
    (end, std::iter::from_fn(|| rx.try_recv().ok()).collect())
}

/// The models of the providers signed in, their variants as efforts, the agents as profiles;
/// a server that refuses the password says so.
#[tokio::test]
async fn the_servers_offer_is_read() {
    let (url, _) = serve(Some("secret")).await;
    let facts = read_opencode(&server(&url, Some("secret")))
        .await
        .expect("read");
    assert_eq!(facts.models[0].id, "anthropic/sonnet");
    assert_eq!(facts.models[0].efforts, ["high"]);
    assert_eq!(facts.profile.as_deref(), Some("build"));
    assert_eq!(facts.profiles.len(), 2);
    let refused = read_opencode(&server(&url, Some("wrong"))).await;
    assert!(format!("{refused:?}").contains("401"), "{refused:?}");
}

/// A supervised turn: the session asks for `bash`, a1pa asks the user and answers; the reply
/// streams by deltas, only its own session's; the step's usage is counted; idle ends it.
#[tokio::test]
async fn a_turn_streams_and_asks() {
    let (url, seen) = serve(None).await;
    let dir = std::env::temp_dir().join(format!("a1pa-test-opencode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let gone = dir.clone();
    let host = Arc::new(Host {
        work: Work::new(vec![dir], Mode::Supervised),
        asked: Mutex::new(Vec::new()),
    });
    let p = OpenCodeAgent::new(server(&url, None));
    let (end, events) = call(&p, "run bash", Arc::clone(&host)).await;
    // The run leaves nothing in the system's temporary folder.
    let _ = std::fs::remove_dir_all(&gone);
    assert!(end.ok, "{}", end.text);
    assert_eq!(end.text, "Done.");
    assert_eq!(host.asked.lock().unwrap().len(), 1);
    let entries: Vec<(Kind, String)> = events
        .iter()
        .filter_map(|e| match e {
            Event::Entry { kind, text } => Some((*kind, text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(entries[0], (Kind::Agent, "Let me look.".to_string()));
    assert_eq!(entries[1].0, Kind::Tool);
    assert!(entries.contains(&(Kind::Echo, "a.rs".to_string())));
    assert!(events.iter().any(
        |e| matches!(e, Event::Usage(u) if u.input == 10 && u.output == 5 && u.cache_read == 3)
    ));
    let requests = seen.lock().unwrap().requests.clone();
    let prompt = requests
        .iter()
        .find(|(_, p, _)| p.ends_with("prompt_async"))
        .unwrap();
    assert_eq!(prompt.2["model"]["modelID"], "sonnet");
    assert_eq!(prompt.2["variant"], "high");
    assert_eq!(prompt.2["system"], "You are a1pa.");
    let reply = requests
        .iter()
        .find(|(_, p, _)| p.starts_with("/permission/"))
        .unwrap();
    assert_eq!(reply.2["reply"], "once");
}

/// A stop while the session works in silence: heard at once, the session's work aborted and the
/// call's own session removed from the server (Smart-Compact on), nothing left running there.
#[tokio::test]
async fn a_stop_is_heard_at_once_and_leaves_nothing_running() {
    let (url, seen) = serve(None).await;
    let p = OpenCodeAgent::new(server(&url, None));
    let host = Arc::new(Host {
        work: None,
        asked: Mutex::new(Vec::new()),
    });
    let stop = CancellationToken::new();
    let later = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        later.cancel();
    });
    let (end, _) = call_until(&p, "hang", host, stop).await;
    assert_eq!(end.stop, Some(Stop::Lost), "{}", end.text);
    let requests = seen.lock().unwrap().requests.clone();
    let asked =
        |method: &str, path: &str| requests.iter().any(|(m, p, _)| m == method && p == path);
    assert!(asked("POST", "/session/ses_1/abort"));
    assert!(asked("DELETE", "/session/ses_1"));
}
