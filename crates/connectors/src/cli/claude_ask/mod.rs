//! Claude Code's permission prompts, answered through its control protocol as the Agent SDK
//! answers them (`--permission-prompt-tool stdio`, verified in the SDK 0.3.246 and Claude Code
//! 2.1.319): Claude Code writes a `control_request` whose `request` is `{subtype: "can_use_tool",
//! tool_name, input, tool_use_id, permission_suggestions, decision_reason, blocked_path, title,
//! description…}`, and waits for a `control_response` with the same `request_id`: `{behavior:
//! "allow", updatedInput}` or `{behavior: "deny", message}`. A `control_cancel_request` takes a
//! request back. A request made before the session's `initialize` comes back in its answer
//! (`pending_permission_requests`), as the SDK reads it. An MCP server's request for input
//! (`elicitation`) is a form filled for the user once they allow it (`elicit`), or declined at once
//! as the SDK declines it without a handler. Any other request is refused at once, so that nothing
//! waits on an answer that never comes.
//!
//! `AskUserQuestion` is no approval: its questions go to the user as questions (`question`), and
//! their answers back in the tool's input, whatever the mode (approving it as it stands would
//! give the model no answer).
//!
//! The `initialize` sent carries no prompt: Claude Code keeps the one of its flags then (it
//! replaces it only with one `initialize` names).

use std::sync::Arc;

use alpaa_core::{ANSWERED, Approval, Covers, Decision, Mode, Need, ToolHost};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::DECLINED;
use super::asking::Asking;
use super::elicit::{self, Form};

mod question;

/// What answering a request needs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tag {
    /// A tool's permission.
    Tool(Tool),
    /// An MCP server's form.
    Form(Form),
    /// `AskUserQuestion`: its answers wait in the slot until the reply takes them.
    Question(Tool, question::Slot),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tool {
    tool: String,
    input: Value,
    tool_use_id: Value,
    suggestions: Value,
}

/// A tool waiting for leave: the request's id, what the user sees, what answering needs.
#[derive(Debug, PartialEq)]
pub(crate) struct Asked {
    pub id: String,
    pub approval: Approval,
    pub tag: Tag,
    /// A tool's permission (not an MCP server's form).
    pub tool: bool,
    /// Claude Code's own removal check (a recursive delete it will not let pass even in full
    /// access), not a rule of the user's.
    pub removal: bool,
}

/// A control message from Claude Code.
#[derive(Debug, PartialEq)]
pub(crate) enum Control {
    Ask(Box<Asked>),
    /// Claude Code took request `id` back.
    Withdrawn(String),
    /// A form only the user could fill: declined at once.
    Decline(String),
    /// A request this does not answer: refused at once.
    Unknown {
        id: String,
        subtype: String,
    },
    /// An answer to a request of ours, with the requests that waited on it.
    Answer(Vec<Control>),
    /// `AskUserQuestion`'s permission: its questions, and what answering needs.
    Question(Box<(alpaa_core::Questions, Tool)>),
}

/// The control message `msg` is; None: it is none.
pub(crate) fn read(msg: &Value) -> Option<Control> {
    match msg["type"].as_str()? {
        "control_response" => Some(Control::Answer(
            msg["response"]["pending_permission_requests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| r["type"] == "control_request")
                .filter_map(read)
                .collect(),
        )),
        "control_cancel_request" => Some(Control::Withdrawn(id_of(&msg["request_id"]))),
        "control_request" => {
            let id = id_of(&msg["request_id"]);
            let request = &msg["request"];
            let subtype = request["subtype"].as_str().unwrap_or_default();
            if subtype == "elicitation" {
                return Some(elicitation(id, request));
            }
            if subtype != "can_use_tool" {
                return Some(Control::Unknown {
                    id,
                    subtype: subtype.to_string(),
                });
            }
            let tool = request["tool_name"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let input = request["input"].clone();
            // The request names files and commands: the conversation's content, trace only.
            tracing::trace!("claude code asks: {request}");
            if tool == question::TOOL
                && let Some(questions) = question::read(&id, &input)
            {
                let tag = Tool {
                    tool,
                    input,
                    tool_use_id: request["tool_use_id"].clone(),
                    suggestions: Value::Null,
                };
                return Some(Control::Question(Box::new((questions, tag))));
            }
            let approval = Approval {
                id: id.clone(),
                need: need(&tool),
                what: what(&tool, &input, request),
                why: why(request),
                tool: tool.clone(),
                input: input.clone(),
                covers: covers(&request["permission_suggestions"]),
            };
            let removal = removal(&tool, request);
            let tag = Tag::Tool(Tool {
                tool,
                input,
                tool_use_id: request["tool_use_id"].clone(),
                suggestions: request["permission_suggestions"].clone(),
            });
            Some(Control::Ask(Box::new(Asked {
                id,
                approval,
                tag,
                tool: true,
                removal,
            })))
        }
        _ => None,
    }
}

/// An MCP server's request for input (`mcp_server_name`, `message`, `mode`,
/// `requested_schema`, as the SDK reads it).
fn elicitation(id: String, request: &Value) -> Control {
    let mode = request["mode"].as_str().unwrap_or("form");
    let Some(form) = elicit::form(mode, &request["requested_schema"]) else {
        return Control::Decline(id);
    };
    let server = request["mcp_server_name"].as_str().unwrap_or("MCP");
    let approval = Approval {
        id: id.clone(),
        need: Need::Other,
        tool: server.to_string(),
        what: request["message"].as_str().unwrap_or_default().to_string(),
        why: None,
        input: request.clone(),
        // For the turn, its form takes the server's "for the session" option.
        // What the form's server keeps is its own: nothing to claim on the card.
        covers: Covers::Unknown,
    };
    let tag = Tag::Form(form);
    Control::Ask(Box::new(Asked {
        id,
        approval,
        tag,
        tool: false,
        removal: false,
    }))
}

/// Whether a request is Claude Code's own removal check, told apart by three signs: a shell
/// command, no ask rule of the user's matched, and the check's own words ("Dangerous rm…", a
/// `sh -c` script it could not check). A deny rule of the user's is not it: that one stands.
fn removal(tool: &str, request: &Value) -> bool {
    let shell = matches!(tool, "Bash" | "PowerShell");
    let ruled = !request["matched_ask_rule"].is_null();
    let reason = request["decision_reason"]
        .as_str()
        .unwrap_or_default()
        .trim();
    let words = reason
        .get(..12)
        .is_some_and(|head| head.eq_ignore_ascii_case("dangerous rm"))
        || reason == "This shell -c script runs rm and could not be checked";
    shell && !ruled && words
}

fn id_of(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// What a tool's action needs, by Claude Code's tool names.
fn need(tool: &str) -> Need {
    match tool {
        "Bash" | "PowerShell" | "BashOutput" | "KillBash" | "KillShell" | "Monitor" => {
            Need::Command
        }
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Need::Edit,
        "Read" | "Glob" | "Grep" | "LS" | "NotebookRead" => Need::Read,
        _ => Need::Other,
    }
}

/// What the action would do, as the user approves it: the command itself, else the file or
/// address it touches, else Claude Code's own title for it, else the tool and its input.
fn what(tool: &str, input: &Value, request: &Value) -> String {
    let field = |k: &str| input[k].as_str().filter(|s| !s.trim().is_empty());
    let said = |k: &str| request[k].as_str().filter(|s| !s.trim().is_empty());
    field("command")
        .or_else(|| field("file_path"))
        .or_else(|| field("notebook_path"))
        .or_else(|| field("path"))
        .or_else(|| field("url"))
        .or_else(|| field("plan"))
        .or_else(|| said("title"))
        .or_else(|| said("description"))
        .map_or_else(|| format!("{tool} {input}"), str::to_string)
}

/// Why Claude Code asks, in its words, when it says.
fn why(request: &Value) -> Option<String> {
    request["decision_reason"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

/// A line of Claude Code's input.
fn line(v: &Value) -> String {
    format!("{v}\n")
}

/// The answer to request `id`.
pub(crate) fn answer(id: &str, tag: &Tag, decision: Decision) -> String {
    let response = match tag {
        Tag::Tool(tool) => permission(tool, decision),
        Tag::Form(form) => form.answer(decision, false),
        Tag::Question(tool, slot) => {
            let answers = slot.take();
            let given = answers.as_deref().filter(|_| decision.allows());
            question::permission(&tool.input, &tool.tool_use_id, given)
        }
    };
    success(id, response)
}

/// A request's answer, as a line of Claude Code's input.
fn success(id: &str, response: Value) -> String {
    line(
        &json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}),
    )
}

/// What a form only the user could fill gets: declined, as the SDK declines it.
pub(crate) fn decline(id: &str) -> String {
    success(id, json!({"action": "decline"}))
}

/// A tool's permission, as the user decided it.
fn permission(tag: &Tool, decision: Decision) -> Value {
    let mut response = match decision {
        Decision::Allow | Decision::AllowTurn => {
            json!({"behavior": "allow", "updatedInput": tag.input})
        }
        Decision::Deny => json!({"behavior": "deny", "message": DECLINED}),
        Decision::Answered => json!({"behavior": "deny", "message": ANSWERED}),
    };
    if decision == Decision::AllowTurn {
        response["updatedPermissions"] = session_rules(tag);
    }
    response["decisionClassification"] = json!(match decision {
        Decision::Allow => "user_temporary",
        Decision::AllowTurn => "user_permanent",
        Decision::Deny | Decision::Answered => "user_reject",
    });
    if tag.tool_use_id.is_string() {
        response["toolUseID"] = tag.tool_use_id.clone();
    }
    response
}

/// The tool call a request is about, when it names one: Claude Code's id for it.
pub(crate) fn tool_use(tag: &Tag) -> Option<&str> {
    match tag {
        Tag::Tool(tool) | Tag::Question(tool, _) => tool.tool_use_id.as_str(),
        Tag::Form(_) => None,
    }
}

/// What "allow the like of it until the call ends" covers, as `session_rules` answers it: the
/// rules Claude Code suggests (a shell's pattern as it reads, another tool's as `Tool(pattern)`,
/// a tool's name alone for all of it), else the whole tool. A suggestion of another type (a mode,
/// folders) counts as the like of it: every request of its need.
fn covers(suggestions: &Value) -> Covers {
    let Some(all) = suggestions.as_array().filter(|a| !a.is_empty()) else {
        return Covers::Tool;
    };
    // Allocated: a pattern or two, once per request.
    let mut patterns = Vec::new();
    for s in all {
        // A mode, folders added, a rule that is not an allow: what that grants is Claude Code's
        // to say, and the card claims nothing rather than too much.
        if s["type"] != "addRules" || !matches!(s["behavior"].as_str(), None | Some("allow")) {
            return Covers::Unknown;
        }
        for rule in s["rules"].as_array().into_iter().flatten() {
            let Some(tool) = rule["toolName"].as_str().filter(|t| !t.is_empty()) else {
                return Covers::Unknown;
            };
            // Owned: the pattern goes with the approval to every front end.
            patterns.push(match rule["ruleContent"].as_str() {
                Some(content) if matches!(tool, "Bash" | "PowerShell") => content.to_string(),
                Some(content) => format!("{tool}({content})"),
                None => tool.to_string(),
            });
        }
    }
    // Suggestions that add no rule add nothing (`session_rules` sends them back as they are).
    match patterns.is_empty() {
        true => Covers::Unknown,
        false => Covers::Patterns(patterns),
    }
}

/// What "allow the like of it until the call ends" adds: Claude Code's own suggestions for the
/// session (the rest of this call), else the whole tool for the session.
fn session_rules(tag: &Tool) -> Value {
    let suggested: Vec<Value> = tag
        .suggestions
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let mut s = s.clone();
            s["destination"] = json!("session");
            s
        })
        .collect();
    if suggested.is_empty() {
        json!([{"type": "addRules", "rules": [{"toolName": tag.tool}], "behavior": "allow", "destination": "session"}])
    } else {
        Value::Array(suggested)
    }
}

/// The refusal of a request this does not answer.
pub(crate) fn refuse(id: &str, why: &str) -> String {
    line(
        &json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": why}}),
    )
}

/// The control request that opens a session as the Agent SDK opens it, before the first message.
/// `forwardSubagentText`: its subagents' replies, tool calls and results come with the call that
/// started each one, to follow them (`claude_subagents`); a version that lacks the field leaves it
/// unread.
pub(crate) fn initialize() -> String {
    line(
        &json!({"type": "control_request", "request_id": "a1pa-init", "request": {"subtype": "initialize", "forwardSubagentText": true}}),
    )
}

/// The control message a line of Claude Code's output is, if it is one: only those lines name
/// the protocol at all, so the others are read once, by the stream.
pub(crate) fn control(line: &str) -> Option<Control> {
    if !line.contains("\"control_") {
        return None;
    }
    let msg: Value = serde_json::from_str(line).ok()?;
    read(&msg)
}

/// a1pa's own tools that only read (the user's conversations, `alpaa_engine::subchats::prompt`
/// `LIST` and `READ`), after the prefix Claude Code names them with (`claude_stream::PREFIX`):
/// never asked about, in any mode, Plan included (docs/CONNECTORS.md §6.3). A read of what the
/// user's own a1pa holds has nothing to approve, and a card for it would hold a turn nobody
/// watches (the command line's background host).
const READS: [&str; 2] = ["list_chats", "read_chat"];

/// What a control message from Claude Code calls for, in a session that runs in `mode` (as it
/// said itself; None: a chat, or not said yet). A permission request goes to the user, but in
/// Auto (what Claude Code still forwards is approved on its own), Claude Code's own removal
/// check in full access (approved: the user chose to be asked nothing) and a1pa's own reads
/// (`READS`). A session that fell back from Auto runs in Manual: its requests come to the user.
/// A withdrawn request is dropped, a form only the user could fill is declined, any other
/// request is refused at once.
pub(crate) fn on_control(
    control: Control,
    tools: Option<&Arc<dyn ToolHost>>,
    mode: Option<Mode>,
    asking: &mut Asking<Tag>,
    input: &UnboundedSender<String>,
) {
    match control {
        Control::Ask(asked) => {
            let Asked {
                id,
                approval,
                tag,
                tool,
                removal,
            } = *asked;
            // A request delivered twice is asked once.
            if asking.is_open(&id) {
                return;
            }
            let auto = mode == Some(Mode::Auto) || (mode == Some(Mode::Full) && removal);
            let ours = approval
                .tool
                .strip_prefix(crate::cli::claude_stream::PREFIX)
                .is_some_and(|t| READS.contains(&t));
            if tool && (auto || ours) {
                tracing::debug!("claude code asked about {}: approved", approval.tool);
                let _ = input.send(answer(&id, &tag, Decision::Allow));
                return;
            }
            match tools {
                Some(tools) => asking.push(id, tag, tools.approve(approval)),
                None => {
                    let _ = input.send(refuse(&id, "no one to ask"));
                }
            }
        }
        Control::Question(asked) => {
            let (questions, tool) = *asked;
            let id = questions.id.clone();
            // A request delivered twice is asked once.
            if asking.is_open(&id) {
                return;
            }
            let Some(tools) = tools else {
                let _ = input.send(refuse(&id, "no one to ask"));
                return;
            };
            let (slot, wait) = crate::cli::question::ask(tools.as_ref(), questions);
            asking.push(id, Tag::Question(tool, slot), wait);
        }
        Control::Decline(id) => {
            tracing::debug!("claude code: an MCP server asked for what only a form can give");
            let _ = input.send(decline(&id));
        }
        Control::Withdrawn(id) => asking.withdraw(&id),
        Control::Unknown { id, subtype } => {
            tracing::debug!("claude code asked {subtype}: refused");
            let why = format!("a1pa does not answer {subtype}");
            let _ = input.send(refuse(&id, &why));
        }
        Control::Answer(held) => {
            for control in held {
                on_control(control, tools, mode, asking, input);
            }
        }
    }
}

#[cfg(test)]
mod tests;
