//! What the model reads to write a commit message, kept in one place: its instructions, then
//! the repository's own rules about commits, its latest subjects for the style, the names of the
//! files changed, and the changes themselves, cut to a budget (their head and their tail).

use std::path::Path;

use alpaa_git::CommitInput;

use crate::context::{Call, Part, Spread};

/// The instructions of every commit message call: no tools, the message only.
pub const SYSTEM: &str = concat!(
    "You write the commit message for a set of changes in a git repository. The message is a \
     subject line of at most 72 characters, then, only if the changes need it, a blank line and \
     a short body that says what changed and why. No quotes, no code fences, no sign-off. ",
    crate::words::plain_writing!(),
    " Follow the repository's own rules about commits and the style of its recent subjects when \
     they are given; otherwise write the subject in English, in the imperative mood. Put the \
     message between <message> and </message>, and write nothing outside them."
);

/// Bytes of the changes the model reads at most (their head and their tail), of the new files'
/// beginnings, and of the repository's rules.
pub(crate) const DIFF_BUDGET: usize = 24_000;
const NEW_FILES_BUDGET: usize = 8_000;
const RULES_BUDGET: usize = 2_000;
/// A line about commits longer than this is a paragraph that mentions them, not a rule.
const LONGEST_RULE: usize = 400;
/// The names of the files changed, listed before the changes, at most.
const NAMES: usize = 200;
/// Where a repository says how its commits are written.
const RULE_FILES: [&str; 3] = ["AGENTS.md", "CONTRIBUTING.md", "CLAUDE.md"];

/// The request: everything the model needs, in its order; and where its context goes
/// (`context`): the instructions, the repository's rules, its latest subjects, the changes (the
/// files' names, the diff, the new files' beginnings), the last words that ask for the message.
pub(crate) fn prompt(input: &CommitInput, rules: Option<&str>) -> (String, Spread) {
    let mut out = String::new();
    let mut spread = Spread::of(Call::Commit, 0);
    spread.add(Part::System, SYSTEM.len());
    if let Some(rules) = rules {
        out.push_str("The repository's own rules about commits:\n<rules>\n");
        out.push_str(rules);
        out.push_str("\n</rules>\n\n");
    }
    spread.add(Part::Rules, out.len());
    let mut at = out.len();
    if !input.subjects.is_empty() {
        out.push_str("The latest commit subjects, newest first:\n<subjects>\n");
        for s in &input.subjects {
            out.push_str(s);
            out.push('\n');
        }
        out.push_str("</subjects>\n\n");
    }
    spread.add(Part::Subjects, out.len() - at);
    at = out.len();
    let names = names(input);
    if !names.is_empty() {
        out.push_str("Files changed:\n");
        for n in names.iter().take(NAMES) {
            out.push_str("- ");
            out.push_str(n);
            out.push('\n');
        }
        if names.len() > NAMES {
            out.push_str(&format!("- and {} more\n", names.len() - NAMES));
        }
        out.push('\n');
    }
    if !input.diff.trim().is_empty() {
        out.push_str("The changes:\n<diff>\n");
        out.push_str(&cut(&input.diff, DIFF_BUDGET, input.diff_dropped));
        out.push_str("\n</diff>\n\n");
    }
    if !input.new_files.is_empty() {
        out.push_str("New files, their beginning:\n<new-files>\n");
        let mut room = NEW_FILES_BUDGET;
        for (path, head) in &input.new_files {
            let head = cut(head, room, 0);
            room = room.saturating_sub(head.len());
            out.push_str(&format!("=== {path} ===\n{head}\n"));
        }
        out.push_str("</new-files>\n\n");
    }
    spread.add(Part::Changes, out.len() - at);
    at = out.len();
    out.push_str(
        "Write the commit message for these changes, between <message> and </message>, and \
nothing else.",
    );
    spread.add(Part::Task, out.len() - at);
    (out, spread)
}

/// The files the changes touch, in their order: those of the diff, then the new ones.
fn names(input: &CommitInput) -> Vec<String> {
    let mut out: Vec<String> = input
        .diff
        .lines()
        .filter_map(|l| l.strip_prefix("diff --git a/"))
        .filter_map(|rest| rest.split(" b/").next())
        .map(str::to_string)
        .collect();
    for (path, _) in &input.new_files {
        if !out.contains(path) {
            out.push(path.clone());
        }
    }
    out
}

/// `text` within `budget` bytes: whole if it fits, else its head (two thirds) and its tail, cut
/// at line ends where it can, and how much was left out between them. `dropped`: bytes already
/// left out of `text` where its head meets its tail (a diff read within bounds); they are in the
/// middle that is cut, and counted with it.
pub(crate) fn cut(text: &str, budget: usize, dropped: usize) -> String {
    if text.len() <= budget && dropped == 0 {
        // Whole, as the prompt keeps it.
        return text.to_string();
    }
    let head_room = budget * 2 / 3;
    let tail_room = budget - head_room;
    let mut head_end = floor_char(text, head_room);
    if let Some(nl) = text[..head_end].rfind('\n') {
        head_end = nl + 1;
    }
    let mut tail_start = ceil_char(text, text.len() - tail_room);
    if let Some(nl) = text[tail_start..].find('\n') {
        tail_start += nl + 1;
    }
    let tail_start = tail_start.max(head_end);
    format!(
        "{}[... {} bytes left out ...]\n{}",
        &text[..head_end],
        tail_start - head_end + dropped,
        &text[tail_start..]
    )
}

fn floor_char(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil_char(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// What the repository's own files say about commits, within a budget: the sections whose
/// heading speaks of them first, then the shorter lines that do (a rule is said in a line; a long
/// paragraph that mentions commits in passing is not one), kept in the files' order. None when
/// they say nothing.
pub(crate) fn rules(root: &Path) -> Option<String> {
    // (file, line, text, in a section about commits)
    let mut found: Vec<(usize, usize, String, bool)> = Vec::new();
    for (f, name) in RULE_FILES.iter().enumerate() {
        let Ok(text) = std::fs::read_to_string(root.join(name)) else {
            continue;
        };
        for (k, (line, section)) in rules_in(&text).into_iter().enumerate() {
            if line.len() <= LONGEST_RULE || section {
                found.push((f, k, line.to_string(), section));
            }
        }
    }
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by_key(|&i| (!found[i].3, found[i].2.len()));
    let mut kept: Vec<usize> = Vec::new();
    let mut room = RULES_BUDGET;
    for i in order {
        let line = &found[i].2;
        if line.len() < room && !kept.iter().any(|&j| found[j].2 == *line) {
            room -= line.len() + 1;
            kept.push(i);
        }
    }
    kept.sort_by_key(|&i| (found[i].0, found[i].1));
    let out: Vec<&str> = kept.iter().map(|&i| found[i].2.as_str()).collect();
    (!out.is_empty()).then(|| out.join("\n"))
}

/// The lines of a Markdown text about commits, and whether each is in a section under a
/// heading that names them (kept whole); every other line that names them too.
fn rules_in(text: &str) -> Vec<(&str, bool)> {
    let speaks = |l: &str| l.to_lowercase().contains("commit");
    let level = |l: &str| l.chars().take_while(|c| *c == '#').count();
    let mut out = Vec::new();
    // The level of the heading whose section is being kept.
    let mut section: Option<usize> = None;
    for line in text.lines() {
        let heading = level(line);
        if heading > 0 {
            section = match section {
                Some(at) if heading > at => Some(at),
                _ if speaks(line) => Some(heading),
                _ => None,
            };
        }
        if (section.is_some() || speaks(line)) && !line.trim().is_empty() {
            out.push((line, section.is_some()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(diff: &str) -> CommitInput {
        CommitInput {
            root: ".".into(),
            diff: diff.into(),
            diff_dropped: 0,
            new_files: vec![("src/new.rs".into(), "fn new() {}\n".into())],
            subjects: vec!["feat(git): push by refspec".into(), "fix: typo".into()],
        }
    }

    /// A long change keeps its head and its tail, says how much was left out, and every file's
    /// name still shows before it.
    #[test]
    fn a_long_change_keeps_its_ends_and_its_names() {
        let mut diff = String::new();
        for k in 0..2000 {
            diff.push_str(&format!("diff --git a/f{k}.rs b/f{k}.rs\n+line {k} é\n"));
        }
        let text = prompt(&input(&diff), None).0;
        assert!(text.contains("- f0.rs\n") && text.contains("- f199.rs\n"));
        assert!(text.contains("- and 1801 more\n"));
        let cut = cut(&diff, DIFF_BUDGET, 0);
        assert!(cut.len() <= DIFF_BUDGET + 64, "{}", cut.len());
        assert!(cut.starts_with("diff --git a/f0.rs"));
        assert!(cut.trim_end().ends_with("+line 1999 é"));
        assert!(cut.contains("bytes left out"));
        // Cut at line ends: no line is broken in two.
        assert!(cut.lines().all(|l| l.starts_with("diff --git")
            || l.starts_with("+line")
            || l.starts_with("[...")));
        assert_eq!(super::cut("short", 100, 0), "short");
        // Read within bounds: what was never read is counted with what is cut (42 bytes of
        // the 100 read, between a head of 40 and a tail of 18, and the 1 000 never read).
        let said = super::cut(&"a\n".repeat(50), 60, 1_000);
        assert!(said.contains("[... 1042 bytes left out ...]"), "{said}");
    }

    /// The subjects, the rules and the new files are all there, the instructions apart.
    #[test]
    fn the_request_holds_the_style_the_rules_and_the_new_files() {
        let (text, spread) = prompt(
            &input("diff --git a/a.rs b/a.rs\n+x\n"),
            Some("Commits: Conventional Commits in English."),
        );
        // Every byte of the request is in one part, the instructions apart.
        assert_eq!(
            spread.text_bytes() as usize,
            SYSTEM.len() + text.len(),
            "{spread:?}"
        );
        assert!(spread.bytes_of(Part::Rules) > 0 && spread.bytes_of(Part::Changes) > 0);
        assert!(text.contains("<subjects>\nfeat(git): push by refspec\nfix: typo\n</subjects>"));
        assert!(text.contains("<rules>\nCommits: Conventional Commits in English.\n</rules>"));
        assert!(text.contains("- a.rs\n- src/new.rs\n"));
        assert!(text.contains("=== src/new.rs ===\nfn new() {}"));
        assert!(text.ends_with("between <message> and </message>, and nothing else."));
        assert!(SYSTEM.contains("<message>"));
    }

    /// A section about commits is kept whole, with its subsections; other lines only when they
    /// name commits.
    #[test]
    fn the_rules_are_the_lines_about_commits() {
        let text = "# Project\n\nSome intro.\n\n## Commit messages\n\nUse Conventional Commits.\n\n### Scope\n\nName the crate.\n\n## Tests\n\nRun them.\nNever commit secrets.\n";
        let lines: Vec<&str> = rules_in(text).into_iter().map(|(l, _)| l).collect();
        assert_eq!(
            lines,
            [
                "## Commit messages",
                "Use Conventional Commits.",
                "### Scope",
                "Name the crate.",
                "Never commit secrets.",
            ]
        );
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(rules(dir.path()), None);
        std::fs::write(dir.path().join("AGENTS.md"), text).unwrap();
        std::fs::write(dir.path().join("CLAUDE.md"), "Never commit secrets.\n").unwrap();
        let found = rules(dir.path()).unwrap();
        assert_eq!(found.matches("Never commit secrets.").count(), 1);
    }

    /// Long paragraphs that mention commits in passing never crowd out the short rule.
    #[test]
    fn a_short_rule_wins_over_long_paragraphs() {
        let mut text = String::new();
        for k in 0..20 {
            text.push_str(&format!(
                "- Paragraph {k}: {} commit {}\n",
                "x".repeat(150),
                "y".repeat(150)
            ));
        }
        text.push_str(
            "Commits, when asked: Conventional Commits in English (`feat(memory): ...`).\n",
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), text).unwrap();
        let found = rules(dir.path()).unwrap();
        assert!(found.contains("Conventional Commits in English"), "{found}");
        assert!(found.len() <= RULES_BUDGET);
    }
}
