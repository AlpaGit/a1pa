//! A reply cut by the output limit goes on in the next request of the same call, and shows and
//! is logged as one reply.
//!
//! The cut output is sent back whole (its thoughts keep their signatures), each tool call it
//! held is answered "not run" (its input may be cut, and a call left without a result is
//! refused by the APIs), and a note asks the model to go on. The reply being written when the
//! limit fell is held back and joined to what the next request writes; anything that would
//! drop it from the screen (a retry, a stop, a failure) logs it first.

use alpaa_core::Kind;
use serde_json::Value;

use super::wire::{Back, Step};

/// What the next request asks after a cut (the model's language, like every prompt).
pub(crate) const GO_ON: &str = "Your last reply was cut off by the output limit. Go on from the exact \
character where it stopped: do not repeat, recap or apologize. Write any tool call again whole.";

/// The result of a tool call written in a cut reply.
pub(crate) const NOT_RUN: &str =
    "Not run: your reply was cut off by the output limit while you wrote it.";

/// Cut twice in a row with nothing but thoughts: the model makes no headway, so the call ends
/// as before this existed (a stop reason the user sees) instead of paying for more of the same.
pub(crate) const DRY: u32 = 2;

/// Cuts in a row a call goes on from. A reply that fills the output limit this many times
/// (128 000 tokens each) is a model repeating itself far more often than a real answer: the
/// call ends with all it wrote kept and logged, and "go on" from the user takes it further.
pub(crate) const CUTS: u32 = 4;

/// The reply texts of an output, in order, as the API wrote them (a logged reply is trimmed:
/// the blanks where the limit fell are read here). The Messages and Responses wires name them
/// `text`, in blocks typed `text` or `output_text`, at most one level down; a Chat Completions
/// message's `content` is its text.
fn raw(out: &[Value]) -> Vec<&str> {
    let mut texts = Vec::new();
    for item in out {
        if let Some(text) = item["content"].as_str() {
            texts.push(text);
            continue;
        }
        let parts = match item["content"].as_array() {
            Some(content) => content.iter().collect(),
            None => vec![item],
        };
        for part in parts {
            if matches!(part["type"].as_str(), Some("text" | "output_text"))
                && let Some(text) = part["text"].as_str()
            {
                texts.push(text);
            }
        }
    }
    texts
}

/// Takes the reply that was being written when the limit fell, with the blanks it ended on, to
/// join to what comes next: only when the step is that reply alone. A tool call after it means
/// the limit fell in the call; anything logged beside it (a server tool's results) would end the
/// reply on screen while it is held: both stay replies of their own.
pub(crate) fn hold(step: &mut Step) -> Option<String> {
    if !step.uses.is_empty() || !matches!(step.entries.as_slice(), [(Kind::Agent, _)]) {
        return None;
    }
    let (_, mut text) = step.entries.pop()?;
    if let Some(last) = raw(&step.out).last() {
        text.push_str(&last[last.trim_end().len()..]);
    }
    Some(text)
}

/// Puts a held reply in front of a step's first entry when that is a reply (the two read as
/// one, with the blanks the step's output began on), else as its own reply first.
pub(crate) fn join(entries: &mut Vec<(Kind, String)>, held: Option<String>, out: &[Value]) {
    let Some(held) = held else { return };
    match entries.first_mut() {
        Some((Kind::Agent, text)) => {
            let blanks = raw(out)
                .first()
                .map(|t| &t[..t.len() - t.trim_start().len()])
                .unwrap_or_default();
            text.insert_str(0, blanks);
            text.insert_str(0, &held);
        }
        _ => entries.insert(0, (Kind::Agent, held.trim_end().to_string())),
    }
}

/// Whether a cut step wrote anything the user or a tool would see.
pub(crate) fn dry(step: &Step, held: &Option<String>) -> bool {
    held.is_none() && step.uses.is_empty() && step.entries.is_empty()
}

/// The cut output as it goes back: a thought cut before its signature came is left out (the
/// API refuses a thought it cannot check), and so is a call of a tool the API runs itself (its
/// web search) whose result the cut left out (refused without it); the rest goes as it was
/// written.
pub(crate) fn sent_back(out: Vec<Value>) -> Vec<Value> {
    // Allocated: the ids of the API's own calls that have their result, copied out before the
    // output moves (a few short ids, on a cut step only).
    let answered: Vec<String> = out
        .iter()
        .filter(|b| {
            b["type"]
                .as_str()
                .is_some_and(|t| t.ends_with("_tool_result"))
        })
        .filter_map(|b| b["tool_use_id"].as_str().map(str::to_string))
        .collect();
    out.into_iter()
        .filter(|b| {
            b["type"] != "thinking" || b["signature"].as_str().is_some_and(|s| !s.is_empty())
        })
        .filter(|b| {
            b["type"] != "server_tool_use"
                || b["id"]
                    .as_str()
                    .is_some_and(|id| answered.iter().any(|a| a == id))
        })
        .collect()
}

/// The results of a cut step's tool calls: none ran.
pub(crate) fn not_run(step: &Step) -> Vec<Back> {
    step.uses
        .iter()
        .map(|u| Back {
            id: u.id.clone(),
            text: NOT_RUN.to_string(),
            fail: true,
            imgs: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::wire::{Halt, Use};
    use serde_json::json;

    fn step(entries: Vec<(Kind, &str)>, uses: usize) -> Step {
        let uses = (0..uses)
            .map(|i| Use {
                id: format!("t{i}"),
                name: "lookup".into(),
                input: None,
                text: "lookup {".into(),
            })
            .collect();
        let entries = entries
            .into_iter()
            .map(|(k, t)| (k, t.to_string()))
            .collect();
        Step::answered(Vec::new(), uses, entries).halted(Halt::Cut, "stopped: max_tokens")
    }

    #[test]
    fn the_reply_being_written_is_held_and_joined_to_the_next() {
        let mut cut = step(vec![(Kind::Agent, "The quick brown fo")], 0);
        let held = hold(&mut cut);
        assert_eq!(held.as_deref(), Some("The quick brown fo"));
        assert!(cut.entries.is_empty());
        let mut next = vec![(Kind::Agent, "x jumps.".to_string())];
        join(&mut next, held, &[]);
        assert_eq!(
            next,
            vec![(Kind::Agent, "The quick brown fox jumps.".to_string())]
        );
    }

    #[test]
    fn the_blanks_where_the_limit_fell_are_kept() {
        // Anthropic: text blocks; the logged reply was trimmed.
        let mut cut = step(vec![(Kind::Agent, "The quick")], 0);
        cut.out = vec![
            json!({"type": "thinking", "thinking": "t "}),
            json!({"type": "text", "text": "The quick "}),
        ];
        let held = hold(&mut cut);
        assert_eq!(held.as_deref(), Some("The quick "));
        // OpenAI: a message's output text; the next one begins on a blank.
        let out = [
            json!({"type": "reasoning", "summary": [{"type": "summary_text", "text": " no"}]}),
            json!({"type": "message", "content": [{"type": "output_text", "text": "\nbrown fox."}]}),
        ];
        let mut next = vec![(Kind::Agent, "brown fox.".to_string())];
        join(&mut next, held, &out);
        assert_eq!(next[0].1, "The quick \nbrown fox.");
    }

    #[test]
    fn a_held_reply_before_anything_else_stays_a_reply_of_its_own() {
        let mut next = vec![(Kind::Echo, "sources".to_string())];
        join(&mut next, Some("Half ".into()), &[]);
        assert_eq!(next[0], (Kind::Agent, "Half".to_string()));
        let mut none = Vec::new();
        join(&mut none, None, &[]);
        assert!(none.is_empty());
    }

    #[test]
    fn only_a_reply_alone_is_held() {
        let mut cut = step(vec![(Kind::Agent, "Said."), (Kind::Echo, "sources")], 0);
        assert_eq!(hold(&mut cut), None);
        assert_eq!(cut.entries.len(), 2);
        let mut beside = step(vec![(Kind::Echo, "sources"), (Kind::Agent, "Half")], 0);
        assert_eq!(
            hold(&mut beside),
            None,
            "a result logged beside it would end it on screen"
        );
        let mut call = step(vec![(Kind::Agent, "Let me check.")], 1);
        assert_eq!(
            hold(&mut call),
            None,
            "the limit fell in the call written after it"
        );
    }

    #[test]
    fn a_thought_cut_before_its_signature_is_left_out() {
        let out = vec![
            json!({"type": "thinking", "thinking": "done", "signature": "s"}),
            json!({"type": "text", "text": "Half"}),
            json!({"type": "thinking", "thinking": "cut"}),
        ];
        let back = sent_back(out);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0]["signature"], "s");
    }

    #[test]
    fn every_call_of_a_cut_reply_is_answered_not_run() {
        let cut = step(vec![], 2);
        let backs = not_run(&cut);
        assert_eq!(backs.len(), 2);
        assert!(backs.iter().all(|b| b.fail && b.text == NOT_RUN));
        assert_eq!(backs[1].id, "t1");
        assert!(!dry(&cut, &None), "a call written is headway");
        assert!(dry(&step(vec![], 0), &None), "thoughts alone are not");
        assert!(!dry(&step(vec![], 0), &Some("x".into())));
    }
}
