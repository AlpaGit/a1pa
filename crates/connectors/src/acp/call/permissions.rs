//! Permission requests and their asynchronous user answers.

use super::*;

impl Call<'_> {
    pub(super) fn requested(&mut self, method: &str, id: &Value, params: &Value) {
        if method != "session/request_permission" {
            // Owned wire response: the writer outlives the protocol line we are answering.
            self.line(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}}));
            return;
        }
        // Owned: permission state outlives the protocol line while the user answers.
        let mut call = params["toolCall"].clone();
        // Owned: the tool id is retained by the pending answer and its result.
        let tool = call["toolCallId"].as_str().unwrap_or_default().to_string();
        // The kind as the request says, else as the call's update said.
        // Owned: permission policy and the pending answer retain the kind independently.
        let kind = call["kind"]
            .as_str()
            .map(str::to_string)
            .or_else(|| self.kinds.get(&tool).cloned())
            .unwrap_or_else(|| "other".to_string());
        // Owned: the journalled permission call must carry its resolved kind.
        call["kind"] = Value::from(kind.as_str());
        self.updates.started(&call);
        let options = &params["options"];
        let policy = match &self.tools {
            Some(_) => ask::policy(self.work.as_ref(), &kind, &self.allowed),
            // A background call has no one to ask.
            None => Policy::Reject,
        };
        match policy {
            // Owned outcomes: each answer crosses the independent writer's channel.
            Policy::Allow => {
                let full_switch = kind == "switch_mode"
                    && self
                        .work
                        .as_ref()
                        .is_some_and(|w| w.mode == alpaa_core::Mode::Full);
                self.respond(
                    id,
                    if full_switch {
                        ask::switch_full(options)
                    } else {
                        ask::outcome(options, true)
                    },
                );
            }
            Policy::Reject => {
                self.updates.refused.insert(tool);
                self.respond(id, ask::outcome(options, false));
            }
            Policy::Ask => {
                // Owned display data: the approval host retains it until the user answers.
                let approval = ask::approval(&call);
                let Some(tools) = &self.tools else {
                    return;
                };
                let answer = tools.approve(approval);
                // Owned: the pending map and asynchronous answer need the same stable key.
                let key = format!("{id}");
                let tag = Tag {
                    // Owned: the answer outlives the request it was read from.
                    id: id.clone(),
                    // Owned: the answer retains the offered options after the line is gone.
                    options: options.clone(),
                    call: tool,
                    kind,
                };
                // Owned: kept until the user answers, for a stop to answer it.
                self.pending.insert(key.clone(), id.clone());
                self.asking.push(key, tag, answer);
            }
        }
    }

    /// The user answered a permission request.
    pub(in super::super) fn answer(&mut self, tag: Tag, decision: Decision) {
        // Owned lookup key: request ids can be numbers or strings, as on insertion.
        self.pending.remove(&format!("{}", tag.id));
        let allow = ask::allows(decision);
        match decision {
            Decision::AllowTurn => {
                self.allowed.insert(tag.kind);
            }
            Decision::Deny | Decision::Answered => {
                // Said in its result, by how the user declined it.
                let words = crate::cli::refusal(decision);
                self.updates.denied.insert(tag.call, words);
            }
            Decision::Allow => {}
        }
        self.respond(&tag.id, ask::outcome(&tag.options, allow));
        // Declined by the user's message: the prompt stops at once, and the message goes on in
        // the same session, as the user's next words (docs/CONNECTORS.md §6.3). A refusal told
        // in the result alone is passed over by an agent that goes on with its plan.
        if decision == Decision::Answered && !self.answering {
            self.answering = true;
            if let Some(session) = &self.session {
                // Owned wire value: the writer holds the cancel after this borrow ends.
                self.line(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}));
            }
        }
    }
}
