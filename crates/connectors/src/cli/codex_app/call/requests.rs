//! Codex's requests to the user (approvals, an MCP server's forms), and their answers.

use alpaa_core::{Approval, Covers, Decision, Need};
use serde_json::{Value, json};

use super::super::reply::{Reply, Tag, closed, reply};
use super::Call;
use crate::cli::codex_app_stream::key;
use crate::cli::elicit;
use crate::cli::question;

impl Call<'_> {
    /// The user's answer to one of Codex's requests.
    pub(in crate::cli::codex_app) fn answer(&mut self, tag: Tag, decision: Decision) {
        if matches!(tag.reply, Reply::Decision) {
            match decision {
                Decision::AllowTurn => {
                    self.allowed.insert(tag.need);
                }
                Decision::Deny | Decision::Answered => {
                    // Said in its result, by how the user declined it.
                    let words = crate::cli::refusal(decision);
                    self.stream.denied.insert(tag.item.clone(), words);
                }
                Decision::Allow => {}
            }
        }
        self.rpc.respond(&tag.id, reply(&tag.reply, decision));
    }

    /// One of Codex's requests: an approval goes to the user (once, however often it comes),
    /// the like of one allowed until the call ends is allowed again, the rest is refused at once.
    pub(super) fn request(&mut self, id: Value, method: &str, p: &Value) {
        if self.asking.is_open(&key(&id)) {
            return;
        }
        let item = key(&p["itemId"]);
        let doing = self.stream.doing.get(&item).cloned();
        let reason = p["reason"].as_str().filter(|r| !r.trim().is_empty());
        let (need, tool, what, reply) = match method {
            "item/commandExecution/requestApproval" => {
                let host = p["networkApprovalContext"]["host"].as_str();
                let command = p["command"].as_str().map(str::to_string);
                let what = command.or(doing).unwrap_or_else(|| "a command".into());
                let what = match host {
                    // The network it would reach, beside the command.
                    Some(host) => format!("{what}\n{host}"),
                    None => what,
                };
                let need = if host.is_some() {
                    Need::Other
                } else {
                    Need::Command
                };
                (need, "commandExecution".to_string(), what, Reply::Decision)
            }
            "item/fileChange/requestApproval" => {
                let what = doing
                    .or_else(|| reason.map(str::to_string))
                    .unwrap_or_else(|| "file changes".into());
                (Need::Edit, "fileChange".to_string(), what, Reply::Decision)
            }
            "item/permissions/requestApproval" => {
                let asked = p["permissions"].clone();
                let what = serde_json::to_string_pretty(&asked).unwrap_or_default();
                let need = access(&asked);
                (
                    need,
                    "permissions".to_string(),
                    what,
                    Reply::Permissions(asked),
                )
            }
            "item/tool/requestUserInput" => {
                self.ask_user(id, p);
                return;
            }
            "mcpServer/elicitation/request" => {
                let form = elicit::form(
                    p["mode"].as_str().unwrap_or_default(),
                    &p["requestedSchema"],
                );
                match form {
                    Some(form) => {
                        let server = p["serverName"].as_str().unwrap_or("MCP").to_string();
                        let what = p["message"].as_str().unwrap_or_default().to_string();
                        (Need::Other, server, what, Reply::Form(form))
                    }
                    None => {
                        tracing::debug!("codex: an MCP server asked for what only a form can give");
                        self.rpc.respond(&id, json!({"action": "decline"}));
                        return;
                    }
                }
            }
            _ => {
                tracing::debug!("codex asked {method}: refused");
                self.rpc
                    .refuse(&id, &format!("a1pa does not handle {method}"));
                return;
            }
        };
        if matches!(reply, Reply::Decision) && self.allowed.contains(&need) {
            self.rpc
                .respond(&id, json!({"decision": "acceptForSession"}));
            return;
        }
        // For the turn: every command or change of its need (answered here, `allowed`). An
        // access asked is granted for the rest of the call by either answer, and a form's server
        // keeps what it keeps: nothing to claim on the card.
        let covers = match &reply {
            Reply::Decision => Covers::Need,
            Reply::Permissions(_) | Reply::Form(_) | Reply::Questions(..) => Covers::Unknown,
        };
        let approval = Approval {
            id: key(&id),
            need,
            tool,
            what,
            why: reason.map(str::to_string),
            input: p.clone(),
            covers,
        };
        // A background call has no tools, and never asks (its policy): refused if it does.
        let answer = match &self.tools {
            Some(tools) => tools.approve(approval),
            None => Box::pin(async { Decision::Deny }),
        };
        let tag = Tag {
            id: id.clone(),
            reply,
            need,
            item,
        };
        self.asking.push(key(&id), tag, answer);
    }
}

impl Call<'_> {
    /// Codex's own questions (`request_user_input`, `{questions: [{id, header, question,
    /// isOther, isSecret, options: [{label, description}]}], isBlocking}`, read in its
    /// app-server's protocol): they go to the user as questions, and their answers back by each
    /// question's id. A choice whose label ends with "(Recommended)" is the one the model
    /// recommends; a secret answer is hidden on screen, and words of the user's own to a question
    /// that takes only its choices go as the user's message (`reply::questions`).
    fn ask_user(&mut self, id: Value, p: &Value) {
        let text = |v: &Value, k: &str| {
            v[k].as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                // Owned: the card keeps its words.
                .map(str::to_string)
        };
        // Allocated: the questions, kept with the conversation until answered.
        let asked: Vec<alpaa_core::Question> = p["questions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|q| {
                let choices = q["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|o| {
                        let label = text(o, "label")?;
                        let (label, recommended) = match question::recommended(&label) {
                            Some(bare) => (bare.to_string(), true),
                            None => (label, false),
                        };
                        Some(alpaa_core::Choice {
                            label,
                            detail: text(o, "description").unwrap_or_default(),
                            recommended,
                        })
                    })
                    .collect();
                Some(alpaa_core::Question {
                    head: text(q, "header").unwrap_or_default(),
                    text: text(q, "question")?,
                    context: String::new(),
                    choices,
                    multi: false,
                    blocks: p["isBlocking"].as_bool().unwrap_or(true),
                    secret: q["isSecret"].as_bool().unwrap_or(false),
                    closed: closed(q),
                })
            })
            .collect();
        let tools = match &self.tools {
            Some(tools) if !asked.is_empty() => tools,
            // A background call never asks; questions it could not read are answered with none.
            _ => {
                self.rpc.respond(&id, json!({"answers": {}}));
                return;
            }
        };
        let questions = alpaa_core::Questions {
            id: key(&id),
            questions: asked,
        };
        let (slot, wait) = question::ask(tools.as_ref(), questions);
        let tag = Tag {
            // Cloned: the reply names the request.
            id: id.clone(),
            // Cloned: the reply answers them by the ids Codex gave.
            reply: Reply::Questions(p["questions"].clone(), slot),
            need: Need::Other,
            item: key(&p["itemId"]),
        };
        self.asking.push(key(&id), tag, wait);
    }
}

/// What the access a permissions request asks needs: a write is a file change, a read a read
/// anything else (the network) is other.
fn access(asked: &Value) -> Need {
    let fs = &asked["fileSystem"];
    let wants = |access: &str| {
        fs[access].as_array().is_some_and(|l| !l.is_empty())
            || fs["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| e["access"] == access)
    };
    if wants("write") {
        Need::Edit
    } else if wants("read") {
        Need::Read
    } else {
        Need::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_access_needs() {
        assert_eq!(
            access(&json!({"fileSystem": {"write": ["D:/x"]}})),
            Need::Edit
        );
        assert_eq!(
            access(&json!({"fileSystem": {"entries": [{"access": "read", "path": "D:/y"}]}})),
            Need::Read
        );
        assert_eq!(access(&json!({"network": {"enabled": true}})), Need::Other);
    }
}
