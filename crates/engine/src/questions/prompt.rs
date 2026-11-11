//! What the models read of questions, in English, written once: the `ask` tool (fixed from every
//! conversation's first turn on), its answer, and the user's message that carries their answers
//! (a message `user`, its head fixed, read back by the interfaces: `said::read`).

use alpaa_core::{Answer, Choice, Question, ToolSpec};
use serde_json::{Value, json};

/// The tool's name, the same for our loop and the local MCP server.
pub const NAME: &str = "ask";

/// The `ask` tool: the agent puts its questions to the user as data (each a card the user
/// answers with a click), never as a list in its reply. It never waits: it answers at once.
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME.into(),
        description: "Ask the user to decide, as questions with choices, instead of listing decisions in your reply: each one shows as a card the user answers in one click, or in their own words. Never ask what you can decide yourself. Recommend clearly: mark one choice recommended (several for a question that takes several). A question blocks only for an action that reaches outside or can't be undone (publish, delete remotely, spend, force-push): don't take that action until its answer comes. For any other, apply your recommendation, say so in your reply, and go on. This returns at once, with the answers known now; the others come later in one message of the user's. Pass next to say what you will do next: the user starts it in one click.".into(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "questions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "question": { "type": "string", "description": "The question, in one line." },
                            "context": { "type": "string", "description": "What the user needs to know to answer, in two lines at most." },
                            "options": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "additionalProperties": false,
                                    "properties": {
                                        "label": { "type": "string", "description": "The choice, in a few words." },
                                        "detail": { "type": "string", "description": "What it means or implies, in a line." },
                                        "recommended": { "type": "boolean" }
                                    },
                                    "required": ["label"]
                                },
                                "description": "The choices, your recommended one first; none for an answer in the user's own words."
                            },
                            "multiple": { "type": "boolean", "description": "Several choices may be taken together." },
                            "blocks": { "type": "boolean", "description": "You wait for its answer before the action that depends on it." }
                        },
                        "required": ["question"]
                    }
                },
                "next": { "type": "string", "description": "What you will do next, in a few words." }
            }
        }),
    }
}

/// What a call of the tool asks: its questions, the recommended choices first, and what the
/// agent does next. Err: how to call it.
pub(crate) fn read(input: &Value) -> Result<(Vec<Question>, Option<String>), &'static str> {
    // Cloned: the repair owns what it mends (a call's few fields).
    let input = alpaa_core::repair_input(input.clone(), &spec().schema);
    let text = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            // Owned: the question keeps its words.
            .map(str::to_string)
    };
    let flag = |v: &Value, k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let mut questions = Vec::new();
    for q in input
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(line) = text(q, "question") else {
            return Err(NO_QUESTION);
        };
        // Allocated: the choices, kept with the question.
        let mut choices: Vec<Choice> = q
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|o| {
                Some(Choice {
                    label: text(o, "label")?,
                    detail: text(o, "detail").unwrap_or_default(),
                    recommended: flag(o, "recommended"),
                })
            })
            .collect();
        // The recommended first, as the cards show them; the others in their order.
        choices.sort_by_key(|c| !c.recommended);
        questions.push(Question {
            head: String::new(),
            text: line,
            context: text(q, "context").unwrap_or_default(),
            multi: flag(q, "multiple") && choices.len() > 1,
            choices,
            blocks: flag(q, "blocks"),
            secret: false,
            closed: false,
        });
    }
    let next = text(&input, "next");
    if questions.is_empty() && next.is_none() {
        return Err(NOTHING);
    }
    Ok((questions, next))
}

pub(crate) const NOTHING: &str =
    "Nothing asked: pass questions (each with its question, and its options), or next.";
pub(crate) const NO_QUESTION: &str = "Each question needs its question, in one line.";
pub(crate) const NO_CHAT: &str = "This chat is gone.";

/// What the tool answers: for each question, its answer when the user's standing choice took it
/// at once (`known`), else what the agent does meanwhile; then the next step, offered.
pub(crate) fn answer(questions: &[Question], known: &[Option<Answer>], next: bool) -> String {
    let mut out = match questions.len() {
        0 => String::new(),
        1 => "Asked 1 question; its card shows to the user.\n".to_string(),
        n => format!("Asked {n} questions; their cards show to the user.\n"),
    };
    for (k, q) in questions.iter().enumerate() {
        let said = match known.get(k).and_then(Option::as_ref) {
            Some(a) => format!("the user's answer: {}.", a.words(q)),
            None if q.blocks => WAIT_BLOCKS.to_string(),
            None => match recommended_words(q) {
                Some(words) => WAIT_APPLY.replace("{choice}", &words),
                None => WAIT_OPEN.to_string(),
            },
        };
        // Allocated: one line per question, once per call.
        out.push_str(&format!("{}. \"{}\": {said}\n", k + 1, q.text));
    }
    if next {
        out.push_str(NEXT);
    }
    out.trim_end().to_string()
}

/// The labels of the choices `q` recommends, joined by ", "; None: it recommends none.
pub(crate) fn recommended_words(q: &Question) -> Option<String> {
    let at = q.recommended();
    (!at.is_empty()).then(|| Answer::Picked(at).words(q))
}

const WAIT_BLOCKS: &str = "waits for the user's answer. Don't take the action that depends on it; their answer comes as a message. Meanwhile, go on with what does not depend on it, or end your turn saying what you did.";
const WAIT_APPLY: &str = "not answered yet. Apply your recommendation ({choice}), say so in your reply, and go on; the user's answer comes later as a message.";
const WAIT_OPEN: &str = "not answered yet. Go on with what does not depend on it; the user's answer comes later as a message.";
const NEXT: &str = "Your next step shows to the user, who can start it in one click.";

/// The head of the user's message that carries their answers.
pub const ANSWERS: &str = "Answers to your questions:\n\n";
/// Before an answer in the user's own words.
pub const OWN: &str = "In my own words: ";
/// After an answer that replaces one taken on its own: `{was}`, the one the agent was told.
pub const CHANGED: &str = " (my answer changes: it was {was})";
/// The head of the message of the "Continue" chip: the next step follows.
pub const GO_ON: &str = "Go on with your next step: ";
/// In place of a secret's answer (Codex's `isSecret`) when it goes by message: a secret is
/// never written in the chat, where every interface would show it.
pub const SECRET: &str =
    "(a secret, given in a1pa and kept out of this chat: ask for it again when you need it)";

/// The user's message for answers `answers` (each its question, the answer, and the one taken
/// on its own it replaces), as it is logged: one paragraph per question.
pub fn message(answers: &[(&Question, &Answer, Option<&str>)]) -> String {
    let mut out = String::from(ANSWERS);
    for (k, (q, a, was)) in answers.iter().enumerate() {
        if k > 0 {
            out.push_str("\n\n");
        }
        let words = match a {
            _ if q.secret => SECRET.to_string(),
            // Without blank lines: a paragraph is a question, for the model as for `said::read`.
            Answer::Own(text) => format!("{OWN}{}", without_blank_lines(text)),
            picked => picked.words(q).replace('\n', " "),
        };
        let changed = was
            .filter(|_| !q.secret)
            .map(|w| CHANGED.replace("{was}", w))
            .unwrap_or_default();
        // One line: the interfaces read the question back up to its end (`said::read`).
        let line = q.text.replace('\n', " ");
        // Allocated: one paragraph per question, once per message.
        out.push_str(&format!("{}. {line}\n{words}{changed}", k + 1));
    }
    out
}

/// `text` trimmed, its blank lines left out.
fn without_blank_lines(text: &str) -> String {
    // Borrowed: the lines kept, joined once per answer.
    let lines: Vec<&str> = text
        .trim()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    lines.join("\n")
}

/// The message of the "Continue" chip, for next step `next`.
pub fn go_on(next: &str) -> String {
    // Allocated: the message's text, once per click.
    format!("{GO_ON}{}", next.trim())
}
