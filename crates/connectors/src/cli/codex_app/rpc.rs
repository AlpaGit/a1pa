//! Our side of the JSON-RPC connection to Codex's app server: requests we send, and what each
//! one was, until its answer comes.

use std::collections::HashMap;

use alpaa_core::Say;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

/// What one of our requests was.
pub(super) enum Sent {
    Init,
    /// This conversation's thread, resumed (`session`).
    Resume,
    /// A fresh thread.
    Thread,
    /// A turn's start, with the messages of a turn that follows another (none for the first):
    /// a start that fails gives them back.
    Turn(Vec<Say>),
    /// Messages steered into the turn under way.
    Steer(Vec<Say>),
    Limits,
    /// a1pa's skills, as an extra root of the app server's.
    Roots,
}

pub(super) struct Rpc {
    input: UnboundedSender<String>,
    next: u64,
    sent: HashMap<u64, Sent>,
}

impl Rpc {
    pub(super) fn new(input: UnboundedSender<String>) -> Rpc {
        Rpc {
            input,
            next: 0,
            sent: HashMap::new(),
        }
    }

    fn line(&self, v: &Value) {
        let _ = self.input.send(format!("{v}\n"));
    }

    pub(super) fn request(&mut self, method: &str, params: Value, what: Sent) {
        self.next += 1;
        self.sent.insert(self.next, what);
        self.line(&json!({"id": self.next, "method": method, "params": params}));
    }

    /// What request `id` was, now that its answer came.
    pub(super) fn answered(&mut self, id: &Value) -> Option<Sent> {
        self.sent.remove(&id.as_u64()?)
    }

    /// Whether messages steered in still wait on their answer.
    pub(super) fn steering(&self) -> bool {
        self.sent.values().any(|s| matches!(s, Sent::Steer(_)))
    }

    /// The messages of steers and starts that were never answered, in the order they went.
    pub(super) fn untaken(&mut self) -> Vec<Say> {
        let mut ids: Vec<u64> = self.sent.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| match self.sent.remove(&id) {
                Some(Sent::Steer(says) | Sent::Turn(says)) => Some(says),
                _ => None,
            })
            .flatten()
            .collect()
    }

    pub(super) fn notify(&self, method: &str) {
        self.line(&json!({"method": method}));
    }

    pub(super) fn respond(&self, id: &Value, result: Value) {
        self.line(&json!({"id": id, "result": result}));
    }

    pub(super) fn refuse(&self, id: &Value, why: &str) {
        self.line(&json!({"id": id, "error": {"code": -32601, "message": why}}));
    }
}
