//! An agent's permission requests (`session/request_permission`), answered by the
//! conversation's mode or by the user.
//!
//! The protocol names what a tool does (`kind`: `read`, `edit`, `delete`, `move`, `search`,
//! `execute`, `think`, `fetch`, `switch_mode`, `other`) and offers options of four kinds
//! (`allow_once`, `allow_always`, `reject_once`, `reject_always`). The mode decides what goes on
//! its own and what reaches the user, the same for every agent: never by the agent's name.
//! "Once" is picked whenever the agent offers it: "always" may be written into the agent's
//! own settings, beyond this call, and goes only when the agent offers nothing else.

use std::collections::HashSet;

use alpaa_core::{Approval, Decision, Mode, Need, Work};
use serde_json::{Value, json};

/// How a request is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    Allow,
    /// Refused without asking: a chat has no folder for the agent's own tools to act in, as a
    /// chat of the other coding agents runs read-only and never asks.
    Reject,
    Ask,
}

/// What a tool does, as the protocol names it.
pub(super) fn need(kind: &str) -> Need {
    match kind {
        "execute" => Need::Command,
        "edit" | "delete" | "move" => Need::Edit,
        "read" | "search" => Need::Read,
        _ => Need::Other,
    }
}

/// What reads and nothing else: it goes in every mode.
fn reads(kind: &str) -> bool {
    matches!(kind, "read" | "search" | "think")
}

/// How the conversation's mode answers a tool of `kind` (`work`: None in a chat). `allowed`:
/// the kinds the user allowed for this call.
pub(crate) fn policy(work: Option<&Work>, kind: &str, allowed: &HashSet<String>) -> Policy {
    if reads(kind) || allowed.contains(kind) {
        return Policy::Allow;
    }
    let Some(work) = work else {
        return Policy::Reject;
    };
    match work.mode {
        // Reads only, as a chat: what is not a read is refused without asking.
        Mode::Plan => Policy::Reject,
        Mode::Full => Policy::Allow,
        // No review of the agent's own decides for the user: Auto, never offered for these
        // agents (`AcpAgent::modes`), lets file changes go as Edits does.
        Mode::Edits | Mode::Auto if need(kind) == Need::Edit => Policy::Allow,
        Mode::Edits | Mode::Auto | Mode::Supervised => Policy::Ask,
    }
}

/// The option that says `decision`, among those the agent offered: once rather than always.
/// None: it offered none of that kind.
pub(super) fn option(options: &Value, allow: bool) -> Option<String> {
    let (once, always) = if allow {
        ("allow_once", "allow_always")
    } else {
        ("reject_once", "reject_always")
    };
    let list = options.as_array()?;
    let of = |kind: &str| {
        list.iter()
            .find(|o| o["kind"] == kind)
            .and_then(|o| o["optionId"].as_str())
    };
    // Owned: the answer outlives the request it was read from.
    of(once).or_else(|| of(always)).map(str::to_string)
}

/// The answer to a permission request: the option picked, or cancelled when the agent offered
/// no option of that kind (a refusal it cannot be told otherwise).
pub(crate) fn outcome(options: &Value, allow: bool) -> Value {
    match option(options, allow) {
        Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

/// Full access mode switches select the agent's automatic execution option when offered.
pub(crate) fn switch_full(options: &Value) -> Value {
    if let Some(id) = options.as_array().and_then(|list| {
        list.iter()
            .find(|o| o["kind"] == "allow_always")
            .and_then(|o| o["optionId"].as_str())
    }) {
        return json!({"outcome": {"outcome": "selected", "optionId": id}});
    }
    outcome(options, true)
}

/// Whether the user's decision lets the action go.
pub(crate) fn allows(decision: Decision) -> bool {
    matches!(decision, Decision::Allow | Decision::AllowTurn)
}

/// What the user sees of a request: the command itself, else the changes it makes (each file
/// and its lines taken out and put in), else the files it touches, else the agent's title for
/// it, else its kind and input. The tool reads as the protocol names what it does (`kind`, the
/// only name every agent gives), and the agent's title says why, when it says more than that.
pub(crate) fn approval(call: &Value) -> Approval {
    let kind = call["kind"].as_str().unwrap_or("other");
    let input = &call["rawInput"];
    let title = call["title"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let command = match &input["command"] {
        // Owned: the approval keeps it after the request is gone.
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Array(words) => {
            // Borrowed words, joined once into the line shown.
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            (!words.is_empty()).then(|| words.join(" "))
        }
        _ => None,
    };
    let content = call["content"].as_array().map_or(&[][..], Vec::as_slice);
    let diffs = content.iter().filter(|c| c["type"] == "diff");
    // Each change as the card shows it, built once for the approval (it outlives the request).
    let changes: Vec<String> = diffs
        .clone()
        .filter_map(|c| {
            let path = c["path"].as_str()?;
            Some(changed(path, c["oldText"].as_str(), c["newText"].as_str()?))
        })
        .collect();
    // Borrowed paths, joined once when no change says more.
    let paths: Vec<&str> = diffs
        .filter_map(|c| c["path"].as_str())
        .chain(
            call["locations"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| l["path"].as_str()),
        )
        .collect();
    let what = command
        .or_else(|| (!changes.is_empty()).then(|| changes.join("\n")))
        .or_else(|| (!paths.is_empty()).then(|| paths.join("\n")))
        .or_else(|| title.map(str::to_string))
        .unwrap_or_else(|| format!("{kind} {input}"));
    // The title once: not again under the action it already is.
    let why = title.filter(|t| *t != what.trim()).map(str::to_string);
    Approval {
        // Owned: the approval travels to every interface. An agent that gives no id cannot be
        // answered by one, and an empty id says so to the call that reads it.
        id: call["toolCallId"].as_str().unwrap_or_default().to_string(),
        need: need(kind),
        tool: kind.to_string(),
        what,
        why,
        input: input.clone(),
        // For the turn: every request of its kind, until the call ends (`allowed`).
        // The agent's kinds (execute, edit, other) are its protocol's words, and one kind may
        // hold an extension's own gates: the card claims nothing it cannot say plainly.
        covers: alpaa_core::Covers::Unknown,
    }
}

/// A change as the card reads it: the file, then the lines it takes out (`-`) and puts in
/// (`+`), without the lines both texts begin and end with. `old`: None for a new file.
fn changed(path: &str, old: Option<&str>, new: &str) -> String {
    // Borrowed lines of both texts, to find what they share at each end.
    let old: Vec<&str> = old.map_or_else(Vec::new, |o| o.lines().collect());
    let new: Vec<&str> = new.lines().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (out, put) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    // One string for the change, sized once.
    let mut text = String::with_capacity(path.len() + 1 + out.len() * 40 + put.len() * 40);
    text.push_str(path);
    for (sign, lines) in [('-', out), ('+', put)] {
        for line in lines {
            text.push('\n');
            text.push(sign);
            text.push_str(line);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(mode: Mode) -> Work {
        Work::new(vec!["d".into()], mode).unwrap()
    }

    /// Each mode, from the freest to the most supervised; a chat, and Plan, refuse what is not a
    /// read.
    #[test]
    fn the_mode_decides_what_reaches_the_user() {
        let none = HashSet::new();
        for kind in ["read", "search", "think"] {
            assert_eq!(policy(None, kind, &none), Policy::Allow);
            assert_eq!(
                policy(Some(&work(Mode::Supervised)), kind, &none),
                Policy::Allow
            );
        }
        assert_eq!(policy(None, "execute", &none), Policy::Reject);
        // Plan reads as a chat does: a read goes, the rest is refused without a card.
        assert_eq!(
            policy(Some(&work(Mode::Plan)), "read", &none),
            Policy::Allow
        );
        assert_eq!(
            policy(Some(&work(Mode::Plan)), "edit", &none),
            Policy::Reject
        );
        assert_eq!(
            policy(Some(&work(Mode::Full)), "execute", &none),
            Policy::Allow
        );
        assert_eq!(
            policy(Some(&work(Mode::Edits)), "edit", &none),
            Policy::Allow
        );
        assert_eq!(
            policy(Some(&work(Mode::Edits)), "execute", &none),
            Policy::Ask
        );
        assert_eq!(
            policy(Some(&work(Mode::Supervised)), "delete", &none),
            Policy::Ask
        );
        let allowed = HashSet::from(["execute".to_string()]);
        assert_eq!(
            policy(Some(&work(Mode::Supervised)), "execute", &allowed),
            Policy::Allow,
            "allowed for the call"
        );
    }

    /// Once rather than always; nothing of that kind: cancelled.
    #[test]
    fn the_option_picked() {
        let options = json!([
            {"optionId": "a", "name": "Always", "kind": "allow_always"},
            {"optionId": "o", "name": "Once", "kind": "allow_once"},
            {"optionId": "r", "name": "No", "kind": "reject_always"},
        ]);
        assert_eq!(
            switch_full(&options),
            json!({"outcome": {"outcome": "selected", "optionId": "a"}})
        );
        assert_eq!(option(&options, true).as_deref(), Some("o"));
        assert_eq!(option(&options, false).as_deref(), Some("r"));
        let only = json!([{"optionId": "o", "kind": "allow_once"}]);
        assert_eq!(
            outcome(&only, false),
            json!({"outcome": {"outcome": "cancelled"}})
        );
        assert_eq!(
            outcome(&only, true),
            json!({"outcome": {"outcome": "selected", "optionId": "o"}})
        );
    }

    /// The command itself, the lines a change takes out and puts in, else the title; the tool
    /// by what it does, and the title as the reason, said once.
    #[test]
    fn what_the_user_sees() {
        let run = approval(&json!({
            "toolCallId": "t1", "kind": "execute", "title": "Run tests",
            "rawInput": {"command": ["cargo", "test"]},
        }));
        assert_eq!((run.need, run.what.as_str()), (Need::Command, "cargo test"));
        assert_eq!(
            (run.tool.as_str(), run.why.as_deref()),
            ("execute", Some("Run tests"))
        );
        let edit = approval(&json!({
            "toolCallId": "t2", "kind": "edit", "title": "Edit a.rs",
            "content": [
                {"type": "diff", "path": "/d/a.rs", "oldText": "a\nb\nc\nd", "newText": "a\nB\nc\nd"},
                {"type": "diff", "path": "/d/n.rs", "oldText": null, "newText": "x\ny"},
            ],
        }));
        assert_eq!(edit.need, Need::Edit);
        assert_eq!(edit.what, "/d/a.rs\n-b\n+B\n/d/n.rs\n+x\n+y");
        let other = approval(&json!({"toolCallId": "t3", "title": "Fetch the page"}));
        assert_eq!(
            (other.need, other.what.as_str(), other.why),
            (Need::Other, "Fetch the page", None)
        );
    }
}
