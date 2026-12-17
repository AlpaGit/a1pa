//! A tiny local HTTP server answering canned responses, and a fake tool host.

#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use alpaa_core::{Ask, Block, BoxFuture, End, Event, Pick, Provider, Say, ToolHost, ToolSpec};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

/// One canned response.
#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
    /// Sends the body only this far, then holds the connection open.
    pub hang_after: Option<usize>,
    /// Waits this long before answering.
    pub delay: std::time::Duration,
}

impl Reply {
    pub fn sse(events: &[Value]) -> Reply {
        let body: String = events
            .iter()
            .map(|e| {
                format!(
                    "event: {}\ndata: {e}\n\n",
                    e["type"].as_str().unwrap_or("message")
                )
            })
            .collect();
        Reply {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
            body,
            hang_after: None,
            delay: std::time::Duration::ZERO,
        }
    }

    /// A stream as a provider sent it, byte for byte (a recorded fixture, `fixtures/`).
    pub fn recorded(body: &str) -> Reply {
        Reply {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
            body: body.to_string(),
            hang_after: None,
            delay: std::time::Duration::ZERO,
        }
    }

    pub fn error(status: u16, body: Value) -> Reply {
        Reply {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.to_string(),
            hang_after: None,
            delay: std::time::Duration::ZERO,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Reply {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn delay(mut self, ms: u64) -> Reply {
        self.delay = std::time::Duration::from_millis(ms);
        self
    }

    pub fn hang_after(mut self, bytes: usize) -> Reply {
        self.hang_after = Some(bytes);
        self
    }
}

/// A request as the server got it.
#[derive(Clone, Debug)]
pub struct Got {
    pub path: String,
    pub headers: HashMap<String, String>,
    /// Each header's name as sent, lowercase, in order: a name sent twice shows twice.
    pub names: Vec<String>,
    pub body: Value,
    pub at: std::time::Instant,
}

pub struct Server {
    pub url: String,
    pub got: Arc<Mutex<Vec<Got>>>,
}

impl Server {
    /// Answers each request with the next reply, in order.
    pub async fn start(replies: Vec<Reply>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from(replies)));
        let (g, q) = (got.clone(), queue.clone());
        tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    return;
                };
                let (g, q) = (g.clone(), q.clone());
                tokio::spawn(async move { serve(socket, g, q).await });
            }
        });
        Server { url, got }
    }

    pub fn requests(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

async fn serve(
    mut socket: TcpStream,
    got: Arc<Mutex<Vec<Got>>>,
    queue: Arc<Mutex<VecDeque<Reply>>>,
) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let path = lines
        .next()
        .unwrap_or_default()
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let pairs: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let names: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
    let headers: HashMap<String, String> = pairs.into_iter().collect();
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    got.lock().unwrap().push(Got {
        path,
        headers,
        names,
        body,
        at: std::time::Instant::now(),
    });
    let reply = queue
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or_else(|| Reply::error(500, json!({"error": {"message": "no reply left"}})));
    tokio::time::sleep(reply.delay).await;
    let mut out = format!("HTTP/1.1 {} X\r\n", reply.status);
    for (k, v) in &reply.headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str(&format!(
        "content-length: {}\r\nconnection: close\r\n\r\n",
        reply.body.len()
    ));
    let _ = socket.write_all(out.as_bytes()).await;
    match reply.hang_after {
        Some(n) => {
            let _ = socket.write_all(&reply.body.as_bytes()[..n]).await;
            let _ = socket.flush().await;
            std::future::pending::<()>().await;
        }
        None => {
            let _ = socket.write_all(reply.body.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    }
}

/// A tool host with one tool, `lookup`; its first call hands the running call a message.
pub struct FakeTools {
    pub calls: Mutex<Vec<(String, Value)>>,
    pub inbox: Mutex<Option<UnboundedSender<alpaa_core::Input>>>,
    /// The conversation offers the provider's own web search.
    pub web: std::sync::atomic::AtomicBool,
}

impl FakeTools {
    pub fn new(inbox: Option<UnboundedSender<alpaa_core::Input>>) -> Arc<FakeTools> {
        Arc::new(FakeTools {
            calls: Mutex::new(Vec::new()),
            inbox: Mutex::new(inbox),
            web: std::sync::atomic::AtomicBool::new(false),
        })
    }
}

impl ToolHost for FakeTools {
    fn web_search(&self) -> bool {
        self.web.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::new([ToolSpec {
            name: "lookup".into(),
            description: "Read a page of records.".into(),
            schema: json!({"type": "object", "properties": {"id": {"type": "integer"}, "n": {"type": "integer"}}, "required": ["id", "n"]}),
        }])
    }

    fn call(&self, name: String, input: Value) -> BoxFuture<'static, Say> {
        self.calls.lock().unwrap().push((name, input));
        if let Some(tx) = self.inbox.lock().unwrap().take() {
            let _ = tx.send(Say::text("Also: say hi.").into());
        }
        Box::pin(async { Say::text("0+1|hello") })
    }
}

pub fn ask(model: &str, tools: Option<Arc<FakeTools>>) -> Ask {
    Ask {
        pick: Pick {
            connector: format!("test-{}", rand_id()),
            model: model.into(),
            effort: Some("high".into()),
            speed: None,
        },
        system: "You are a1pa.".into(),
        blocks: vec![
            Block::new("<chat>view</chat>", true),
            Block::new("Turn state.", false),
            Block::new("Turn: the user's new message:\n\nHi", true),
        ],
        imgs: Vec::new(),
        foreground: tools.is_some(),
        tools: tools.map(|t| t as Arc<dyn ToolHost>),
    }
}

/// A connector name of its own per test, so the shared single-flight cache never links them.
fn rand_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// Runs a call to its end; its events.
pub async fn run(p: &dyn Provider, ask: Ask, says: Vec<Say>) -> (End, Vec<Event>) {
    let (tx, mut rx) = unbounded_channel();
    let (in_tx, in_rx) = unbounded_channel();
    for s in says {
        in_tx.send(s.into()).unwrap();
    }
    let end = p.call(ask, tx, in_rx, CancellationToken::new()).await;
    drop(in_tx);
    let events = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    (end, events)
}

pub fn entries(events: &[Event]) -> Vec<(alpaa_core::Kind, String)> {
    events
        .iter()
        .filter_map(|e| {
            if let Event::Entry { kind, text } = e {
                Some((*kind, text.clone()))
            } else {
                None
            }
        })
        .collect()
}

pub fn texts(events: &[Event]) -> String {
    events
        .iter()
        .filter_map(|e| {
            if let Event::Text(t) = e {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect()
}

pub fn thoughts(events: &[Event]) -> String {
    events
        .iter()
        .filter_map(|e| {
            if let Event::Thought(t) = e {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect()
}

pub fn usages(events: &[Event]) -> Vec<alpaa_core::Usage> {
    events
        .iter()
        .filter_map(|e| {
            if let Event::Usage(u) = e {
                Some(*u)
            } else {
                None
            }
        })
        .collect()
}

pub fn retries(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, Event::Retry { .. }))
        .count()
}
