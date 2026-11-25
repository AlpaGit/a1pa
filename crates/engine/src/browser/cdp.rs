//! The Chrome DevTools Protocol, as a1pa speaks it to the browser it runs: one WebSocket to the
//! browser, its pages' sessions flattened on it (`Target.attachToTarget` with `flatten`); each
//! call answered by its number, the events apart, to whoever listens.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

/// How long a call may wait for its answer: a page that loads takes its time, a browser gone
/// says so at once.
const ANSWER: Duration = Duration::from_secs(30);
/// Metadata events kept for a listener that lags (never page images): past them, it
/// skips the oldest.
const EVENTS: usize = 256;
/// How long a peer has to answer the closing frame before the socket ends anyway.
const CLOSING: Duration = Duration::from_secs(1);

/// What went wrong with the browser.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CdpError {
    /// The browser could not be reached, or went away, in the system's words.
    #[error("the browser is out of reach: {0}")]
    Gone(String),
    /// It took longer than `ANSWER` to answer.
    #[error("the browser took too long to answer")]
    Timeout,
    /// It answered with an error, in its words.
    #[error("{0}")]
    Said(String),
}

/// An event the browser sent: the session of the page it is about (None: the browser's own),
/// its method and its parameters.
// Metadata can be copied by external callers; the internal bus shares it instead.
#[derive(Clone, Debug, PartialEq)]
pub struct CdpEvent {
    pub session: Option<String>,
    pub method: String,
    pub params: Value,
}

/// Calls waiting for their answer, by number.
type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, CdpError>>>>>;

/// Weak destinations do not keep closed tabs or any former image alive.
type Frames = Arc<Mutex<HashMap<String, Weak<Mutex<super::interface::Presentation>>>>>;

pub(super) struct FrameRoute {
    frames: Frames,
    session: String,
}

impl FrameRoute {
    pub(super) fn session(&self) -> &str {
        &self.session
    }
}

impl Drop for FrameRoute {
    fn drop(&mut self) {
        // One listener per unique attached CDP session. Closed tabs leave no registry history.
        self.frames.lock().remove(&self.session);
    }
}

/// A connection to the browser.
pub struct Cdp {
    out: mpsc::UnboundedSender<Message>,
    waiting: Waiting,
    next: Arc<AtomicU64>,
    events: broadcast::Sender<Arc<CdpEvent>>,
    alive: Arc<AtomicBool>,
    frames: Frames,
    /// The socket's two tasks: ended with the connection, so that no socket outlives it.
    tasks: [tokio::task::AbortHandle; 2],
}

impl Drop for Cdp {
    fn drop(&mut self) {
        // A connection let go without `close` (a browser a1pa started ends with its process)
        // ends its socket now; a closed one ends it within `CLOSING`.
        if self.is_alive() {
            for task in &self.tasks {
                task.abort();
            }
        }
    }
}

impl Cdp {
    /// Connects to the browser's endpoint `ws://127.0.0.1:<port><path>` (its
    /// `DevToolsActivePort` says both).
    pub async fn connect(port: u16, path: &str) -> Result<Cdp, CdpError> {
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|e| CdpError::Gone(e.to_string()))?;
        Self::over(stream, port, path).await
    }

    /// The WebSocket opened on `stream`, already connected to the endpoint at `port` and
    /// `path`: a browser of the user's asks them before it answers.
    pub(super) async fn over(
        stream: tokio::net::TcpStream,
        port: u16,
        path: &str,
    ) -> Result<Cdp, CdpError> {
        // Allocated: the endpoint's address, once a connection.
        let url = format!("ws://127.0.0.1:{port}{path}");
        let (ws, _) = tokio_tungstenite::client_async(url, stream)
            .await
            .map_err(|e| match e {
                // The browser answered and said no (Chromium: 403 when its user refuses).
                tokio_tungstenite::tungstenite::Error::Http(answer) => {
                    // Allocated: the refusal's words, once.
                    CdpError::Said(format!("the browser refused ({})", answer.status()))
                }
                e => CdpError::Gone(e.to_string()),
            })?;
        let (mut sink, mut source) = ws.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<Message>();
        // Shared with the reader, which answers the calls as their answers come.
        let waiting: Waiting = Arc::default();
        let (events, _) = broadcast::channel(EVENTS);
        // Shared by the socket halves and callers: closure is visible before any later call.
        let alive = Arc::new(AtomicBool::new(true));
        // One weak destination per page; the reader replaces its latest decoded image directly.
        let frames: Frames = Arc::default();
        // Writer failure must wake pending calls even if the read half has not ended yet.
        let writer_alive = Arc::clone(&alive);
        let writer_waiting = Arc::clone(&waiting);
        let writer = tokio::spawn(async move {
            while let Some(m) = outgoing.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            disconnected(&writer_alive, &writer_waiting);
        });
        // Each socket task shares metadata/state, never a copy of an image payload.
        let (answers, told) = (Arc::clone(&waiting), events.clone());
        let reader_alive = Arc::clone(&alive);
        let destinations = Arc::clone(&frames);
        let acknowledgements = out.clone();
        // Both ordinary calls and fire-and-forget frame acknowledgements need unique wire ids.
        let next = Arc::new(AtomicU64::new(1));
        let acknowledged = Arc::clone(&next);
        let reader = tokio::spawn(async move {
            while let Some(Ok(m)) = source.next().await {
                let Message::Text(text) = m else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if v.get("method").and_then(Value::as_str) == Some("Page.screencastFrame") {
                    let session = v.get("sessionId").and_then(Value::as_str);
                    if let Some(session) = session {
                        let mut destinations = destinations.lock();
                        if let Some(shown) = destinations.get(session).and_then(Weak::upgrade) {
                            super::frames::image(&shown, &v["params"]);
                        } else {
                            destinations.remove(session);
                        }
                    }
                    if let Some(id) = v.pointer("/params/sessionId") {
                        // Acknowledgements need no answer or retained waiter. The browser limits
                        // in-flight frames until this goes out, independently of metadata consumers.
                        let ack = json!({"id":acknowledged.fetch_add(1, Ordering::Relaxed),
                            "method":"Page.screencastFrameAck", "sessionId":session,
                            "params":{"sessionId":id}});
                        let _ = acknowledgements.send(Message::text(ack.to_string()));
                    }
                    continue;
                }
                if v.get("sessionId").is_none()
                    && v.get("method").and_then(Value::as_str) == Some("Target.detachedFromTarget")
                    && let Some(session) = v.pointer("/params/sessionId").and_then(Value::as_str)
                    && let Some(shown) = destinations.lock().get(session).and_then(Weak::upgrade)
                {
                    // Closed by its browser (the user closed a1pa's tab in their own): marked
                    // here, where no lagging listener can miss it; the lists drop it next.
                    shown.lock().closed = true;
                }
                landed(&answers, &told, v);
            }
            disconnected(&reader_alive, &answers);
        });
        Ok(Cdp {
            out,
            waiting,
            next,
            events,
            alive,
            frames,
            tasks: [writer.abort_handle(), reader.abort_handle()],
        })
    }

    /// Calls `method` with `params`, on the page of `session` (None: the browser itself), and
    /// answers its result.
    pub async fn call(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, CdpError> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut ask = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            ask["sessionId"] = json!(s);
        }
        let (tx, rx) = oneshot::channel();
        {
            let mut waiting = self.waiting.lock();
            // Under the same lock as disconnect draining, so a new waiter cannot miss closure.
            if !self.is_alive() {
                return Err(CdpError::Gone("the connection closed".into()));
            }
            waiting.insert(id, tx);
        }
        if self.out.send(Message::text(ask.to_string())).is_err() {
            self.waiting.lock().remove(&id);
            return Err(CdpError::Gone("the connection closed".into()));
        }
        match tokio::time::timeout(ANSWER, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(CdpError::Gone("the connection closed".into())),
            Err(_) => {
                self.waiting.lock().remove(&id);
                Err(CdpError::Timeout)
            }
        }
    }

    /// The events from now on.
    pub fn events(&self) -> broadcast::Receiver<Arc<CdpEvent>> {
        self.events.subscribe()
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Ends the connection, the browser left as it is: its closing frame goes out, and every
    /// call and tab of the connection sees it gone at once.
    pub(super) fn close(&self) {
        let _ = self.out.send(Message::Close(None));
        disconnected(&self.alive, &self.waiting);
        // A peer that never answers the closing frame does not keep the socket open.
        // Copied: two task handles, for the task that ends them.
        let tasks = self.tasks.clone();
        tokio::spawn(async move {
            tokio::time::sleep(CLOSING).await;
            for task in tasks {
                task.abort();
            }
        });
    }

    pub(super) fn frames(
        &self,
        session: String,
        shown: &Arc<Mutex<super::interface::Presentation>>,
    ) -> FrameRoute {
        // A session key must survive registration; only a weak cross-task destination is retained.
        self.frames
            .lock()
            .insert(session.clone(), Arc::downgrade(shown));
        // The listener's guard removes its key on cancellation, without keeping a tab alive.
        FrameRoute {
            frames: Arc::clone(&self.frames),
            session,
        }
    }
}

fn disconnected(alive: &AtomicBool, waiting: &Waiting) {
    let mut waiting = waiting.lock();
    alive.store(false, Ordering::Release);
    for (_, waiter) in waiting.drain() {
        // Each waiting caller owns its actionable error after the connection has gone.
        let _ = waiter.send(Err(CdpError::Gone("the connection closed".into())));
    }
}

/// A message from the browser: the answer to a call, or an event.
fn landed(waiting: &Waiting, events: &broadcast::Sender<Arc<CdpEvent>>, mut v: Value) {
    if let Some(id) = v.get("id").and_then(Value::as_u64) {
        let Some(waiter) = waiting.lock().remove(&id) else {
            return;
        };
        let answer = match v.get_mut("error") {
            Some(e) => Err(CdpError::Said(
                e.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("the browser refused")
                    // Owned: the error outlives the message.
                    .to_string(),
            )),
            None => Ok(v.get_mut("result").map(Value::take).unwrap_or(Value::Null)),
        };
        let _ = waiter.send(answer);
        return;
    }
    let Some(method) = v.get("method").and_then(Value::as_str) else {
        return;
    };
    let event = CdpEvent {
        session: v
            .get("sessionId")
            .and_then(Value::as_str)
            // Owned: the event travels to its listeners.
            .map(str::to_string),
        // Owned: as above.
        method: method.to_string(),
        params: v.get_mut("params").map(Value::take).unwrap_or(Value::Null),
    };
    // Nobody listens: nothing to tell.
    // Metadata is shared between listener tasks; frames never enter this bounded event bus.
    let _ = events.send(Arc::new(event));
}
