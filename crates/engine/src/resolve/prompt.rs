//! What the model reads to resolve a file's conflicts, kept in one place: its instructions, then
//! the operation and the latest subjects of both sides, the file whole when it is small, and each
//! conflict with what both sides wrote, what they came from, and the lines around it.

use alpaa_git::{Block, ConflictFile, Conflicts, Operation};

use crate::context::{Call, Part, Spread};

/// A file up to this size is shown whole, its markers in it, for the model to see the conflicts
/// in their place; a larger one, only each conflict with its lines around.
const WHOLE_FILE: usize = 12 * 1024;

/// The instructions of every resolution: no tools, the resolutions only. Nothing it writes is
/// shown as it is: the file is.
pub const SYSTEM: &str = "You resolve git conflicts in a user's repository. For each conflict \
     you are given what our side wrote, what their side wrote and, when known, the base they both \
     came from, with the lines around it. Write the text that replaces the conflict: keep what \
     each side meant, combine both changes when both belong in the result, keep the file's style \
     and indentation, and change nothing else. The lines before and after a conflict stay in the \
     file as they are: do not repeat them. For each conflict, in order, answer \
     <resolution n=\"N\">, then the exact lines that replace it, then </resolution>, without git's \
     markers and without code fences. If a conflict cannot be resolved safely, answer \
     <unresolved n=\"N\"/> for it instead. Write nothing outside these tags.";

/// The request for `file`, and where its context goes (`context`): the instructions, the
/// operation and the last words that ask for the resolutions, both sides' latest subjects, the
/// file and its conflicts.
pub(crate) fn prompt(c: &Conflicts, file: &ConflictFile) -> (String, Spread) {
    let mut spread = Spread::of(Call::Resolve, 0);
    spread.add(Part::System, SYSTEM.len());
    use std::fmt::Write;
    let whole = file.text.len() <= WHOLE_FILE;
    let blocks: usize = file
        .blocks
        .iter()
        .map(|b| {
            b.before.len()
                + b.ours.len()
                + b.theirs.len()
                + b.after.len()
                + b.base.as_ref().map_or(0, String::len)
        })
        .sum();
    // Built once per file, at its size: the request the call owns.
    let mut out = String::with_capacity(if whole { file.text.len() } else { 0 } + blocks + 1024);
    let what = match c.operation {
        Some(Operation::Merge) => "a merge (ours: the current branch; theirs: the branch merged)",
        Some(Operation::Rebase) => {
            "a rebase (ours: the branch rebased onto so far; theirs: the commit being replayed)"
        }
        Some(Operation::CherryPick) => {
            "a cherry-pick (ours: the current branch; theirs: the commit picked)"
        }
        Some(Operation::Revert) => "a revert (ours: the current branch; theirs: the revert)",
        None => {
            "changes git could not merge into the working tree (a stash applied, a checkout with \
             --merge)"
        }
    };
    // Writing into a String never fails.
    let _ = write!(out, "The conflicts come from {what}.\n\n");
    spread.add(Part::Task, out.len());
    let mut at = out.len();
    for (side, subjects) in [("Our", &c.ours), ("Their", &c.theirs)] {
        if subjects.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{side} side's latest commits, newest first:");
        for s in subjects {
            let _ = writeln!(out, "- {s}");
        }
        out.push('\n');
    }
    spread.add(Part::Subjects, out.len() - at);
    at = out.len();
    let _ = write!(out, "File: {}\n\n", file.path);
    if whole {
        out.push_str("The whole file, git's markers in it:\n<file>\n");
        out.push_str(&file.text);
        out.push_str("</file>\n\n");
    }
    for (k, b) in file.blocks.iter().enumerate() {
        let _ = writeln!(out, "Conflict {}:", k + 1);
        let parts = [
            ("before", Some(b.before.as_str())),
            ("ours", Some(b.ours.as_str())),
            ("base", b.base.as_deref()),
            ("theirs", Some(b.theirs.as_str())),
            ("after", Some(b.after.as_str())),
        ];
        for (tag, text) in parts {
            match text {
                Some(text) => {
                    let _ = writeln!(out, "<{tag}>");
                    out.push_str(text);
                    if !text.is_empty() && !text.ends_with('\n') {
                        out.push('\n');
                    }
                    let _ = writeln!(out, "</{tag}>");
                }
                None => out.push_str("<base unknown/>\n"),
            }
        }
        out.push('\n');
    }
    spread.add(Part::Changes, out.len() - at);
    at = out.len();
    let _ = write!(
        out,
        "Answer with {} resolution(s), in order.",
        file.blocks.len()
    );
    spread.add(Part::Task, out.len() - at);
    (out, spread)
}

/// The resolutions of `blocks` in the model's answer, in order; None for one it did not resolve
/// (unresolved, missing, still holding a marker or the line between both sides). A code fence
/// around a resolution is the model's, not the file's, unless a side began with one.
pub(crate) fn answers(answer: &str, blocks: &[Block]) -> Vec<Option<String>> {
    (1..=blocks.len())
        .zip(blocks)
        .map(|(n, block)| {
            let open = format!("<resolution n=\"{n}\">");
            let start = answer.find(&open)? + open.len();
            let rest = &answer[start..];
            let end = rest.find("</resolution>")?;
            let body = &rest[..end];
            // The line end right after the tag is the tag's, not the text's.
            let body = body
                .strip_prefix("\r\n")
                .or_else(|| body.strip_prefix('\n'))
                .unwrap_or(body);
            let fenced = [&block.ours, &block.theirs]
                .iter()
                .any(|side| side.trim_start().starts_with("```"));
            let body = if fenced { body } else { unfence(body) };
            // A line of seven `=` alone is git's, unless a side had one.
            let kept = |text: &str| text.lines().any(|l| l.trim_end_matches('\r') == "=======");
            let separator = kept(body)
                && !kept(&block.ours)
                && !kept(&block.theirs)
                && !block.base.as_deref().is_some_and(kept);
            // Owned: the resolution outlives the answer it is cut from.
            Some(body.to_string()).filter(|b| !alpaa_git::has_markers(b) && !separator)
        })
        .collect()
}

/// `body` without the code fence wrapping it whole (its first line opens one, its last closes
/// it), the line end before the closing fence kept.
fn unfence(body: &str) -> &str {
    let Some((first, rest)) = body.split_once('\n') else {
        return body;
    };
    if !first.trim_end().starts_with("```") {
        return body;
    }
    let rest = rest.trim_end_matches(['\r', '\n']);
    let start = first.len() + 1;
    match rest.rsplit_once('\n') {
        // The line end before the fence is the text's.
        Some((inside, last)) if last.trim() == "```" => &body[start..start + inside.len() + 1],
        None if rest.trim() == "```" => "",
        _ => body,
    }
}

/// An answer that resolves every conflict of `request` by keeping both sides, ours first: what
/// the demo connector writes (captures, the scripted runs), never a real model.
pub(crate) fn both_sides(request: &str) -> String {
    // Built once per answer, with each side copied out of the request: a demo's few lines.
    let mut out = String::new();
    let mut n = 0;
    for part in request.split("\nConflict ").skip(1) {
        n += 1;
        let inner = |tag: &str| -> String {
            let open = format!("<{tag}>\n");
            part.split_once(&open)
                .and_then(|(_, rest)| rest.split_once(&format!("</{tag}>")))
                .map(|(body, _)| body.to_string())
                .unwrap_or_default()
        };
        out.push_str(&format!(
            "<resolution n=\"{n}\">\n{}{}</resolution>\n",
            inner("ours"),
            inner("theirs")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(ours: &str) -> Block {
        Block {
            span: 0..0,
            ours: ours.into(),
            base: None,
            theirs: "b\n".into(),
            before: String::new(),
            after: String::new(),
        }
    }

    /// Each resolution is read by its number, the line end after its tag dropped; one left
    /// unresolved, missing, still holding a marker or the line between both sides is none; a
    /// fence around a resolution is dropped, unless a side began with one.
    #[test]
    fn resolutions_are_read_by_their_number() {
        let answer = "<resolution n=\"1\">\nlet a = 1;\nlet b = 2;\n</resolution>\n\
             <unresolved n=\"2\"/>\n<resolution n=\"3\">\n<<<<<<< HEAD\n</resolution>\n\
             <resolution n=\"4\"></resolution>\n\
             <resolution n=\"6\">\nx\n=======\ny\n</resolution>\n\
             <resolution n=\"7\">\n```rust\nlet c = 3;\n```\n</resolution>\n\
             <resolution n=\"8\">\n```\nkept\n```\n</resolution>";
        let mut blocks: Vec<Block> = (0..8).map(|_| block("a\n")).collect();
        blocks[7] = block("```\nkept\n```\n");
        assert_eq!(
            answers(answer, &blocks),
            [
                Some("let a = 1;\nlet b = 2;\n".to_string()),
                None,
                None,
                Some(String::new()),
                None,
                None,
                Some("let c = 3;\n".to_string()),
                Some("```\nkept\n```\n".to_string()),
            ]
        );
    }
}
