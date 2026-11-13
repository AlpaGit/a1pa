//! The Chrome DevTools Protocol, as a1pa speaks it to the browser it runs: one WebSocket to the
//! browser, its pages' sessions flattened on it (`Target.attachToTarget` with `flatten`); each
//! call answered by its number, the events apart, to whoever listens.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

/// How long a call may wait for its answer: a page that loads takes its time, a browser gone
/// says so at once.
const ANSWER: Duration = Duration::from_secs(30);
/// Events kept for a listener that lags (a page's frames and console lines): past them, it
/// skips the oldest.
const EVENTS: usize = 256;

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
#[derive(Clone, Debug, PartialEq)]
pub struct CdpEvent {
    pub session: Option<String>,
    pub method: String,
    pub params: Value,
}

/// Calls waiting for their answer, by number.
type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, CdpError>>>>>;

/// A connection to the browser.
pub struct Cdp {
    out: mpsc::UnboundedSender<Message>,
    waiting: Waiting,
    next: AtomicU64,
    events: broadcast::Sender<CdpEvent>,
}

impl Cdp {
    /// Connects to the browser's endpoint `ws://127.0.0.1:<port><path>` (its
    /// `DevToolsActivePort` says both).
    pub async fn connect(port: u16, path: &str) -> Result<Cdp, CdpError> {
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|e| CdpError::Gone(e.to_string()))?;
        // Allocated: the endpoint's address, once a connection.
        let url = format!("ws://127.0.0.1:{port}{path}");
        let (ws, _) = tokio_tungstenite::client_async(url, stream)
            .await
            .map_err(|e| CdpError::Gone(e.to_string()))?;
        let (mut sink, mut source) = ws.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<Message>();
        // Shared with the reader, which answers the calls as their answers come.
        let waiting: Waiting = Arc::default();
        let (events, _) = broadcast::channel(EVENTS);
        tokio::spawn(async move {
            while let Some(m) = outgoing.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
        });
        let (answers, told) = (Arc::clone(&waiting), events.clone());
        tokio::spawn(async move {
            while let Some(Ok(m)) = source.next().await {
                let Message::Text(text) = m else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                landed(&answers, &told, v);
            }
            // The browser went away: every call still waiting hears it.
            for (_, waiter) in answers.lock().drain() {
                let _ = waiter.send(Err(CdpError::Gone("the connection closed".into())));
            }
        });
        Ok(Cdp {
            out,
            waiting,
            next: AtomicU64::new(1),
            events,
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
        self.waiting.lock().insert(id, tx);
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
    pub fn events(&self) -> broadcast::Receiver<CdpEvent> {
        self.events.subscribe()
    }
}

/// A message from the browser: the answer to a call, or an event.
fn landed(waiting: &Waiting, events: &broadcast::Sender<CdpEvent>, mut v: Value) {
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
    let _ = events.send(event);
}
