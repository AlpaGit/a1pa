//! A pull request's title and description written by a quick model, from the branch's commits
//! and what they change since the default branch, and the repository's own rules: the same models
//! and the same way as a commit message (`commit_msg`), no turn, nothing logged. It streams to the
//! git panel's field, its first line the title, editable before the pull request is made.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::PrInput;

use crate::Inner;
use crate::commit_msg::{Draft, Failure, ROUNDS, call, cut};

/// Bytes of the changes the model reads at most (their head and their tail), and of the commits'
/// messages.
const DIFF_BUDGET: usize = 24_000;
const COMMITS_BUDGET: usize = 8_000;

/// The instructions of every pull request call: no tools, the text only.
pub const SYSTEM: &str = concat!(
    "You write the title and the description of a pull request in a git repository. The first \
     line is the title, at most 72 characters; then a blank line, and a short description in \
     Markdown: what the change does and why, and how it was checked when the commits say so. \
     No code fences around the whole, no sign-off. ",
    crate::words::plain_writing!(),
    " Follow the repository's own rules about pull requests and commits when they are given; \
     otherwise write in English. Put the text between <message> and </message>, and write \
     nothing outside them."
);

/// The request: the repository's rules, the branch's commits, the changes, the last words.
fn prompt(input: &PrInput, rules: Option<&str>) -> String {
    // Allocated: the request, once per pull request written.
    let mut out = String::new();
    if let Some(rules) = rules {
        out.push_str("The repository's own rules:\n<rules>\n");
        out.push_str(rules);
        out.push_str("\n</rules>\n\n");
    }
    out.push_str(&format!(
        "The branch's commits since {}, oldest first:\n<commits>\n",
        input.base
    ));
    let mut room = COMMITS_BUDGET;
    for c in &input.commits {
        let c = cut(c, room, 0);
        room = room.saturating_sub(c.len());
        out.push_str(&c);
        out.push_str("\n---\n");
    }
    out.push_str("</commits>\n\n");
    if !input.diff.trim().is_empty() {
        out.push_str("What the pull request changes:\n<diff>\n");
        out.push_str(&cut(&input.diff, DIFF_BUDGET, input.diff_dropped));
        out.push_str("\n</diff>\n\n");
    }
    out.push_str(
        "Write the pull request's title and description, between <message> and </message>, and \
nothing else.",
    );
    out
}

/// Reads the branch, then asks the models in turn; answers how it ended.
pub(crate) async fn write(
    inner: &Arc<Inner>,
    folder: &Path,
    conversation: Option<&str>,
    send: &impl Fn(Draft),
) -> Draft {
    send(Draft::Asked { model: None });
    let input = match alpaa_git::pr_input(folder, None, DIFF_BUDGET).await {
        Ok(input) => input,
        Err(e) => return Draft::Failed(Failure::Git(e.to_string())),
    };
    if input.commits.is_empty() {
        return Draft::Failed(Failure::Nothing);
    }
    let rules = crate::commit_msg::rules(&input.root);
    let request = prompt(&input, rules.as_deref());
    let picks = inner.commit_picks(conversation);
    if picks.is_empty() {
        return Draft::Failed(Failure::NoConnector);
    }
    let mut round = 0;
    loop {
        let mut worst: Option<Failure> = None;
        for pick in &picks {
            send(Draft::Asked {
                // Copied: the update names the model asked.
                model: Some(pick.model.clone()),
            });
            match call(inner, pick, SYSTEM, &request, true, None, None, send).await {
                Ok(text) => return Draft::Done(text),
                Err(f) => {
                    if worst.as_ref().is_none_or(|w| f.weight() > w.weight()) {
                        worst = Some(f);
                    }
                }
            }
        }
        // An outage is asked again a few times, quietly, as for a commit message; what needs
        // the user is said at once.
        match (worst.unwrap_or(Failure::Down), ROUNDS.get(round)) {
            (Failure::Down, Some(wait)) => {
                send(Draft::Retrying);
                tokio::time::sleep(*wait).await;
                round += 1;
            }
            (failure, _) => return Draft::Failed(failure),
        }
    }
}

/// The field's text cut into the pull request's title (its first line) and description.
pub fn split(text: &str) -> (&str, &str) {
    let text = text.trim();
    match text.split_once('\n') {
        Some((title, body)) => (title.trim(), body.trim()),
        None => (text, ""),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_line_is_the_title() {
        assert_eq!(
            super::split("\nParse empty input\n\nIt returns an empty tree.\n"),
            ("Parse empty input", "It returns an empty tree.")
        );
        assert_eq!(super::split("Only a title"), ("Only a title", ""));
    }
}
