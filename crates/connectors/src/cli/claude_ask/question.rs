//! Claude Code's `AskUserQuestion`, answered through the same permission request as its other
//! tools, as the Agent SDK documents it (code.claude.com, agent-sdk, user input, read
//! 2026-11-11): its input is `{questions: [{question, header, options: [{label, description}],
//! multiSelect}]}`, and the host allows it with `updatedInput` holding the questions as given and
//! `answers`, an object keyed by each question's text whose value is the label chosen, the
//! labels chosen joined by ", " for one that takes several, or the user's own words. A choice
//! whose label ends with "(Recommended)" is the one the model recommends, as its own guidance
//! asks it to mark it.

use alpaa_core::{Answer, Choice, Question, Questions};
use serde_json::{Map, Value, json};

pub(crate) use crate::cli::question::Slot;
use crate::cli::question::{UNANSWERED, recommended};

/// The tool's name, as Claude Code asks for it.
pub(crate) const TOOL: &str = "AskUserQuestion";

/// The questions of `input` (the request `id`), as the cards show them: a label's
/// "(Recommended)" taken off and read as the recommendation. None: no question in it.
pub(crate) fn read(id: &str, input: &Value) -> Option<Questions> {
    let text = |v: &Value, k: &str| {
        v[k].as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            // Owned: the card keeps its words.
            .map(str::to_string)
    };
    // Allocated: the questions, kept with the conversation until answered.
    let questions: Vec<Question> = input["questions"]
        .as_array()?
        .iter()
        .filter_map(|q| {
            let choices = q["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|o| {
                    let label = text(o, "label")?;
                    let (label, recommended) = match recommended(&label) {
                        Some(bare) => (bare.to_string(), true),
                        None => (label, false),
                    };
                    Some(Choice {
                        label,
                        detail: text(o, "description").unwrap_or_default(),
                        recommended,
                    })
                })
                .collect();
            Some(Question {
                head: text(q, "header").unwrap_or_default(),
                text: text(q, "question")?,
                context: String::new(),
                choices,
                multi: q["multiSelect"].as_bool().unwrap_or(false),
                // Its call waits on it: Claude Code goes on only once it is answered.
                blocks: true,
                secret: false,
                closed: false,
            })
        })
        .collect();
    (!questions.is_empty()).then(|| Questions {
        // Owned: the request's id names the questions while they wait.
        id: id.to_string(),
        questions,
    })
}

/// The input Claude Code runs the tool with: its own, with `answers` added, each answer by the
/// question's text as the model wrote it, a choice by its label as the model wrote it.
pub(crate) fn answered(input: &Value, answers: &[Answer]) -> Value {
    // What `read` kept, in its order: the answers and their choices are counted on it.
    let kept = |v: &Value, k: &str| v[k].as_str().is_some_and(|s| !s.trim().is_empty());
    let mut map = Map::new();
    for (q, a) in input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|q| kept(q, "question"))
        .zip(answers)
    {
        let Some(key) = q["question"].as_str() else {
            continue;
        };
        let words = match a {
            Answer::Picked(at) => {
                // Borrowed: the choices `read` kept, a few per question.
                let options: Vec<&Value> = q["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| kept(o, "label"))
                    .collect();
                // Borrowed: the labels as the model wrote them, joined once per answer.
                let labels: Vec<&str> = at
                    .iter()
                    .filter_map(|&k| options.get(k)?["label"].as_str())
                    .collect();
                labels.join(", ")
            }
            // Copied: the user's words go into Claude Code's input.
            Answer::Own(text) => text.clone(),
        };
        // Owned: the key and its answer, in Claude Code's input.
        map.insert(key.to_string(), Value::String(words));
    }
    // Cloned: the questions go back as Claude Code gave them, with the answers beside.
    let mut out = input.clone();
    out["answers"] = Value::Object(map);
    out
}

/// The reply to the tool's permission request: allowed with the answers, or refused with why.
pub(crate) fn permission(input: &Value, tool_use_id: &Value, answers: Option<&[Answer]>) -> Value {
    let mut out = match answers {
        Some(a) => json!({"behavior": "allow", "updatedInput": answered(input, a)}),
        None => json!({"behavior": "deny", "message": UNANSWERED}),
    };
    if tool_use_id.is_string() {
        // Cloned: the id goes back with the reply.
        out["toolUseID"] = tool_use_id.clone();
    }
    out
}
