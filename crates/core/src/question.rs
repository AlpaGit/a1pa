//! Questions an agent asks the user, with choices (docs/CONNECTORS.md §6.3): a CLI's own (Claude
//! Code's `AskUserQuestion`, Codex's `request_user_input`), whose call waits on the answers, and
//! a1pa's own `ask` tool. The engine shows them all as the same cards.

use serde::{Deserialize, Serialize};

/// One choice of a question, as the agent wrote it.
// Clone: a question travels to every front end with its choices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// What it is, in a few words: what the answer names.
    pub label: String,
    /// What it means or implies, in a line; may be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The agent recommends it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recommended: bool,
}

/// A question, as the agent asked it.
// Clone: kept with the conversation, and told to every front end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// A short tag for it (Claude Code's `header`, Codex's); may be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
    /// The question, in one line.
    pub text: String,
    /// What the user needs to know to answer, in a line or two; may be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub context: String,
    /// Its choices; none: the user answers in their own words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// Several choices may be taken together.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multi: bool,
    /// The agent does not take what depends on it until it is answered (else it applies its
    /// recommendation meanwhile).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocks: bool,
    /// Its answer is a secret (Codex's `isSecret`): kept like the others, hidden on screen as a
    /// sensitive value is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    /// The agent takes only its choices (Codex's `isOther: false`): words of the user's own
    /// still answer it, but go to the agent as the user's message rather than to its call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

impl Question {
    /// The choices the agent recommends, by their place; none: it recommends none.
    pub fn recommended(&self) -> Vec<usize> {
        // Allocated: a few places, the answer they make keeps them.
        let picked: Vec<usize> = self
            .choices
            .iter()
            .enumerate()
            .filter(|(_, c)| c.recommended)
            .map(|(k, _)| k)
            .collect();
        match self.multi {
            true => picked,
            // One choice: the first recommended.
            false => picked.into_iter().take(1).collect(),
        }
    }
}

/// The user's answer to a question.
// Clone: kept with its question until it goes, and told to every front end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The choices taken, by their place (one, or several for a question that takes several).
    Picked(Vec<usize>),
    /// Their own words.
    Own(String),
}

impl Answer {
    /// The answer as the agent reads it: the labels taken, joined by ", ", or the user's words.
    pub fn words(&self, q: &Question) -> String {
        match self {
            Answer::Picked(at) => {
                // Allocated: the labels, joined once per answer told.
                let labels: Vec<&str> = at
                    .iter()
                    .filter_map(|&k| q.choices.get(k))
                    .map(|c| c.label.as_str())
                    .collect();
                labels.join(", ")
            }
            // Copied: the words go into the text told to the agent.
            Answer::Own(text) => text.clone(),
        }
    }

    /// Whether it is an answer `q` takes: one choice of its own (several for a question that
    /// takes several), or words that say something.
    pub fn fits(&self, q: &Question) -> bool {
        match self {
            Answer::Picked(at) => {
                !at.is_empty()
                    && (q.multi || at.len() == 1)
                    && at.iter().all(|&k| k < q.choices.len())
            }
            Answer::Own(text) => !text.trim().is_empty(),
        }
    }
}

/// Questions a CLI's own tool asks together, its call waiting on the answers.
// Clone: a test keeps what was asked to compare it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Questions {
    /// The CLI's id for the request: unique within its call.
    pub id: String,
    pub questions: Vec<Question>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(multi: bool) -> Question {
        let choice = |label: &str, recommended| Choice {
            label: label.into(),
            detail: String::new(),
            recommended,
        };
        Question {
            head: String::new(),
            text: "Which?".into(),
            context: String::new(),
            choices: vec![choice("A", false), choice("B", true), choice("C", true)],
            multi,
            blocks: false,
            secret: false,
            closed: false,
        }
    }

    #[test]
    fn an_answer_reads_as_the_labels_it_takes_and_fits_its_question() {
        let one = question(false);
        assert_eq!(one.recommended(), [1], "one choice: the first recommended");
        assert_eq!(question(true).recommended(), [1, 2]);
        assert_eq!(Answer::Picked(vec![2]).words(&one), "C");
        assert_eq!(Answer::Picked(vec![0, 2]).words(&question(true)), "A, C");
        assert_eq!(Answer::Own("my way".into()).words(&one), "my way");
        assert!(Answer::Picked(vec![1]).fits(&one));
        assert!(!Answer::Picked(vec![0, 1]).fits(&one), "one choice only");
        assert!(Answer::Picked(vec![0, 1]).fits(&question(true)));
        assert!(!Answer::Picked(vec![]).fits(&question(true)));
        assert!(!Answer::Picked(vec![3]).fits(&one), "no such choice");
        assert!(!Answer::Own("  ".into()).fits(&one));
    }
}
