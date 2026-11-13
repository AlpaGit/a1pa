//! The call's thread: this conversation's, resumed from a rollout of its opening, its own kept
//! by Codex (Smart-Compact off), or a fresh one.

use serde_json::{Value, json};

use super::super::rpc::Sent;
use super::super::session;
use super::Call;
use alpaa_core::Native;

impl Call<'_> {
    /// The skills' root taken, refused or waited for long enough: the thread opens, once.
    pub(in crate::cli::codex_app) async fn roots_done(&mut self) {
        if let Some((_, version)) = self.roots.take() {
            self.thread_for(version).await;
        }
    }

    /// The call's thread: this conversation's, resumed from a rollout of its opening only
    /// (`session`), else a fresh one.
    pub(super) async fn thread_for(&mut self, version: String) {
        // Cloned: a few bytes (the thread to resume), read while `own` borrows the call.
        if let Some(native) = self.native.clone() {
            return self.own(native);
        }
        let Some(id) = self.key.clone() else {
            return self.fresh();
        };
        let cwd = &self.cwd;
        match session::rollout(&self.dir, &id, cwd, &self.ask.system, &version).await {
            Ok(path) => {
                let p = &self.policy;
                let params = json!({
                    "threadId": id,
                    "path": path.display().to_string(),
                    "cwd": cwd.display().to_string(),
                    "model": self.ask.pick.model,
                    "approvalPolicy": p.approval,
                    "approvalsReviewer": p.reviewer,
                    "sandbox": p.sandbox,
                });
                self.rpc.request("thread/resume", params, Sent::Resume);
            }
            Err(e) => {
                tracing::debug!("codex: could not write the thread's opening ({e}): a fresh one");
                self.fresh();
            }
        }
    }

    /// Smart-Compact off: the conversation's own thread, resumed with its turns, or a new one
    /// kept by Codex, with the user's instructions after its own prompt.
    fn own(&mut self, native: Native) {
        let p = &self.policy;
        let mut params = json!({
            "cwd": self.cwd.display().to_string(),
            "model": self.ask.pick.model,
            "approvalPolicy": p.approval,
            "approvalsReviewer": p.reviewer,
            "sandbox": p.sandbox,
        });
        match native.resume {
            Some(id) => {
                params["threadId"] = json!(id);
                self.rpc.request("thread/resume", params, Sent::Resume);
            }
            None => {
                params["ephemeral"] = json!(false);
                if !self.ask.system.trim().is_empty() {
                    params["developerInstructions"] = json!(&*self.ask.system);
                }
                self.rpc.request("thread/start", params, Sent::Thread);
            }
        }
    }

    /// A fresh thread, ephemeral: nothing of it is saved.
    pub(super) fn fresh(&mut self) {
        let p = &self.policy;
        let params = json!({
            "cwd": self.cwd.display().to_string(),
            "model": self.ask.pick.model,
            "ephemeral": true,
            "approvalPolicy": p.approval,
            "approvalsReviewer": p.reviewer,
            "sandbox": p.sandbox,
        });
        self.rpc.request("thread/start", params, Sent::Thread);
    }
}

/// Whether a resumed thread holds turns: the rollout we wrote holds none, so these would be
/// another's (a thread of that id Codex already knew), and the view must stay the only thing a
/// call carries (docs/MEMORY.md §7).
pub(super) fn has_turns(result: &Value) -> bool {
    result["thread"]["turns"]
        .as_array()
        .is_some_and(|turns| !turns.is_empty())
}
