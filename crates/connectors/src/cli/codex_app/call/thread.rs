//! Codex resumes a native conversation or starts a thread for this call.

use serde_json::json;

use super::super::rpc::Sent;
use super::Call;

impl Call<'_> {
    /// An answer or the deadline opens the thread once.
    pub(in crate::cli::codex_app) fn roots_done(&mut self) {
        if self.roots.take().is_some() {
            self.thread_for();
        }
    }

    pub(super) fn thread_for(&mut self) {
        // Owned by the outgoing request. Borrow the id until JSON serialization.
        let p = &self.policy;
        let mut params = json!({
            "cwd": self.cwd.display().to_string(),
            "model": self.ask.pick.model,
            "approvalPolicy": p.approval,
            "approvalsReviewer": p.reviewer,
            "sandbox": p.sandbox,
        });
        let fork = self.native.as_ref().is_some_and(|n| n.fork);
        match self.native.as_ref().and_then(|n| n.resume.as_deref()) {
            // A copy of the thread, which goes on untouched: answered as a resume is.
            Some(id) if fork => {
                params["threadId"] = json!(id);
                params["excludeTurns"] = json!(true);
                self.rpc.request("thread/fork", params, Sent::Resume);
            }
            Some(id) => {
                params["threadId"] = json!(id);
                self.rpc.request("thread/resume", params, Sent::Resume);
            }
            None => {
                params["ephemeral"] = json!(self.native.is_none());
                if self.native.is_some() && !self.ask.system.trim().is_empty() {
                    params["developerInstructions"] = json!(&*self.ask.system);
                }
                self.rpc.request("thread/start", params, Sent::Thread);
            }
        }
    }
}
