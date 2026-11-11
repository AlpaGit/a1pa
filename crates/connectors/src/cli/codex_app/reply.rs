//! How Codex's requests are answered: an approval's decision, the access it asked, an MCP
//! server's form, the answers to its questions.

use alpaa_core::{Decision, Need};
use serde_json::{Value, json};

use crate::cli::elicit::Form;
use crate::cli::question::Slot;

/// How a request of Codex's is answered.
pub(super) enum Reply {
    /// `{decision}`: a command, a file change.
    Decision,
    /// `{permissions, scope}`: the access asked, granted for the turn or the session.
    Permissions(Value),
    /// `{action, content}`: an MCP server's form, filled as allowing does.
    Form(Form),
    /// `{answers: {id: {answers}}}`: its questions (as Codex gave them), answered by the user
    /// (their answers wait in the slot).
    Questions(Value, Slot),
}

/// What answering one of Codex's requests needs: its id, how, what it needed, and the item it
/// was about.
pub(super) struct Tag {
    pub(super) id: Value,
    pub(super) reply: Reply,
    pub(super) need: Need,
    pub(super) item: String,
}

/// The answer to one of Codex's requests.
pub(super) fn reply(reply: &Reply, decision: Decision) -> Value {
    let allowed = decision.allows();
    let turn = decision == Decision::AllowTurn;
    match reply {
        Reply::Decision => json!({"decision": match decision {
            Decision::Allow => "accept",
            Decision::AllowTurn => "acceptForSession",
            Decision::Deny | Decision::Answered => "decline",
        }}),
        Reply::Permissions(_) if !allowed => json!({"permissions": {}, "scope": "turn"}),
        Reply::Permissions(asked) => {
            json!({"permissions": asked, "scope": if turn { "session" } else { "turn" }})
        }
        Reply::Form(form) => form.answer(decision, true),
        Reply::Questions(asked, slot) => {
            let answers = slot.take().filter(|_| allowed).unwrap_or_default();
            questions(asked, &answers)
        }
    }
}

/// The answers to Codex's questions `asked`, by each one's id: a choice by its label as Codex
/// gave it, the user's own words as they are; none answered, an empty list each. Words of the
/// user's own to a question that takes only its choices (`isOther: false`) are not given to it:
/// they reach the agent as the user's message (`questions::to_calls` in the engine).
fn questions(asked: &Value, answers: &[alpaa_core::Answer]) -> Value {
    // What the request's reading kept, in its order: the answers and their choices are counted
    // on it; a question it left out (no words) is answered with none.
    let kept = |v: &Value, k: &str| v[k].as_str().is_some_and(|s| !s.trim().is_empty());
    let mut out = serde_json::Map::new();
    let mut k = 0;
    for q in asked.as_array().into_iter().flatten() {
        let answer = match kept(q, "question") {
            true => {
                k += 1;
                answers.get(k - 1)
            }
            false => None,
        };
        let Some(id) = q["id"].as_str() else {
            continue;
        };
        // Owned: the labels as Codex gave them, or the user's words, in the reply.
        let said: Vec<String> = match answer {
            Some(alpaa_core::Answer::Picked(at)) => {
                // Borrowed: the choices the reading kept, a few per question.
                let options: Vec<&Value> = q["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| kept(o, "label"))
                    .collect();
                at.iter()
                    .filter_map(|&i| options.get(i)?["label"].as_str().map(str::to_string))
                    .collect()
            }
            Some(alpaa_core::Answer::Own(_)) if closed(q) => Vec::new(),
            Some(alpaa_core::Answer::Own(text)) => vec![text.clone()],
            None => Vec::new(),
        };
        out.insert(id.to_string(), json!({ "answers": said }));
    }
    json!({ "answers": out })
}

/// Whether Codex's question `q` takes only its choices: it says so (`isOther: false`) and has
/// choices to take instead, as the cards read them.
pub(super) fn closed(q: &Value) -> bool {
    let labelled = |o: &Value| o["label"].as_str().is_some_and(|s| !s.trim().is_empty());
    q["isOther"].as_bool() == Some(false)
        && q["options"]
            .as_array()
            .is_some_and(|options| options.iter().any(labelled))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::elicit::form;

    #[test]
    fn answers_to_codex() {
        assert_eq!(
            reply(&Reply::Decision, Decision::Allow),
            json!({"decision": "accept"})
        );
        assert_eq!(
            reply(&Reply::Decision, Decision::AllowTurn),
            json!({"decision": "acceptForSession"})
        );
        assert_eq!(
            reply(&Reply::Decision, Decision::Deny),
            json!({"decision": "decline"})
        );
        let asked = json!({"network": {"enabled": true}});
        let p = Reply::Permissions(asked.clone());
        assert_eq!(
            reply(&p, Decision::AllowTurn),
            json!({"permissions": asked, "scope": "session"})
        );
        assert_eq!(
            reply(&p, Decision::Deny),
            json!({"permissions": {}, "scope": "turn"})
        );
    }

    /// Codex's questions get their answers by id, a choice by its label as Codex gave it; a
    /// question no one could answer gets none.
    #[test]
    fn questions_are_answered_by_id() {
        // A question without words is left out of the cards: the answers count without it,
        // and so do the choices without a label.
        let asked = json!([
            {"id": "blank", "question": " ", "options": null},
            {"id": "db", "question": "Which database?", "options": [{"label": ""}, {"label": "SQLite (Recommended)"}, {"label": "Postgres"}]},
            {"id": "name", "question": "Its name?", "options": null},
            {"id": "only", "question": "Which one?", "isOther": false, "options": [{"label": "A"}]}
        ]);
        let slot = Slot::default();
        // Words of the user's own to a question that takes only its choices: not given to it
        // (they go as the user's message).
        slot.fill(vec![
            alpaa_core::Answer::Picked(vec![1]),
            alpaa_core::Answer::Own("x".into()),
            alpaa_core::Answer::Own("B".into()),
        ]);
        assert_eq!(
            reply(&Reply::Questions(asked.clone(), slot), Decision::Allow),
            json!({"answers": {"blank": {"answers": []}, "db": {"answers": ["Postgres"]}, "name": {"answers": ["x"]}, "only": {"answers": []}}})
        );
        assert_eq!(
            reply(&Reply::Questions(asked, Slot::default()), Decision::Deny),
            json!({"answers": {"blank": {"answers": []}, "db": {"answers": []}, "name": {"answers": []}, "only": {"answers": []}}})
        );
    }

    #[test]
    fn a_form_is_told_the_session() {
        let schema = json!({"properties": {"approve": {"type": "boolean", "default": true}}, "required": ["approve"]});
        let f = form("openaiForm", &schema).expect("a form a1pa can fill");
        assert_eq!(
            reply(&Reply::Form(f), Decision::AllowTurn),
            json!({"action": "accept", "content": {"approve": true}, "_meta": {"persist": "session"}})
        );
    }
}
