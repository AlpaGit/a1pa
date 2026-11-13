//! What a reviewed turn did, read in its messages, and what its reviewer reads of it.

use std::fmt::Write as _;

use alpaa_core::Kind;

use crate::activity::{Act, act};
use crate::subchats::said::{self, Said};
use crate::timing::Part;

/// How much of the request and of the reply goes to the reviewer, in bytes, and how many lines
/// of the changes and commands: it reads the files themselves for the rest.
const WORDS: usize = 8 * 1024;
const LINES: usize = 400;
const COMMANDS: usize = 40;
/// How far back a turn resumed after a restart is looked for where it began, in messages.
const BACK: u64 = 4_096;

/// What a turn did, read in its messages: what it was asked (the messages that opened it and
/// came during it, each with its kind), its calls each with its result, its last reply.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Turn {
    pub asked: String,
    pub calls: Vec<(String, Option<String>)>,
    pub reply: String,
}

impl Turn {
    /// Whether it changed files or ran commands that do more than read, each gone through (one
    /// refused or failed before it ran did nothing): what a review reads.
    pub(crate) fn worked(&self) -> bool {
        self.calls.iter().any(|(call, result)| {
            let through = result.as_deref().is_none_or(crate::changes::went_through);
            through
                && match act(call) {
                    Act::Change(files) => !files.is_empty(),
                    Act::Command(line) => crate::timing::command::part(&line) != Part::Read,
                    _ => false,
                }
        })
    }

    /// The first words of what the user asked, to name its reviewer (six words at most); empty
    /// for a turn something else opened.
    pub(crate) fn named(&self) -> String {
        let first = self.asked.strip_prefix("user: ").unwrap_or_default();
        // Allocated: a few words, once per reviewer.
        let words: Vec<&str> = first.split_whitespace().take(6).collect();
        let mut name = words.join(" ");
        if first.split_whitespace().nth(6).is_some() {
            name.push('…');
        }
        name
    }
}

/// The turn of `mem`'s messages from `from` to `end` (`turn_of`). A turn resumed after a restart
/// opens on a1pa's note: the turn it goes on with is read from where that one began.
pub(crate) fn read_turn(
    mem: &alpaa_memory::Memory,
    from: u64,
    end: u64,
    reviewer: impl Fn(&str) -> bool,
) -> Option<Turn> {
    let from = opener(mem, from);
    turn_of(messages(mem, from, end)?, reviewer)
}

/// The findings the turn of `mem`'s messages from `from` to `end` addressed: for each report of
/// a1pa's reviewer it read past message `after` (the last one counted), wherever it came in the
/// turn, the findings it counted once a file change after it went through (a change whose result
/// never came counts: nothing refused it). With where the last report whose findings it counted
/// lies (None: none counted): a turn asked again (a reconnection) reads it again without counting
/// it twice, and one that addressed nothing yet still can. Reads a report's first page, which
/// counts its findings; a call's text only after a report with findings; a result's first page
/// only for a change.
pub(crate) fn addressed(
    mem: &alpaa_memory::Memory,
    from: u64,
    end: u64,
    after: Option<u64>,
) -> (u64, Option<u64>) {
    let mut at = opener(mem, from);
    let (mut total, mut pending, mut latest, mut last) = (0, 0, None, None);
    // Whether each call waiting for its result changes files (results answer the oldest first);
    // a call made before any report with findings is never read.
    let mut calls: std::collections::VecDeque<bool> = std::collections::VecDeque::new();
    while at < end {
        let Some(r) = mem.message(at) else {
            break;
        };
        let mut page = at;
        while mem.message(page).is_some_and(|m| m.more) && page + 1 < end {
            page += 1;
        }
        match r.kind {
            Kind::Work if after.is_none_or(|a| at > a) => {
                // Allocated: a report's first page, its head, once.
                let head = mem.say(at, at + 1).0;
                if let Some(rep) = said::read(Kind::Work, &head)
                    && rep.said == Said::Reviewed
                {
                    latest = Some(at);
                    pending += rep.findings.unwrap_or(0) as u64;
                }
            }
            Kind::Tool => {
                let change = pending > 0
                    // Allocated: the call whole, once, only while findings wait.
                    && matches!(act(&mem.say(at, page + 1).0), Act::Change(f) if !f.is_empty());
                calls.push_back(change);
            }
            // Allocated: a result's first page, which says whether it went through.
            Kind::Echo
                if calls.pop_front() == Some(true)
                    && crate::changes::went_through(&mem.say(at, at + 1).0) =>
            {
                total += std::mem::take(&mut pending);
                last = latest;
            }
            _ => {}
        }
        at = page + 1;
    }
    // A change cut before its result (a stop, a restart) was not refused.
    if pending > 0 && calls.contains(&true) {
        total += pending;
        last = latest;
    }
    (total, last)
}

/// Where the turn whose messages start at `from` began: a turn resumed after a restart opens on
/// a1pa's note, and goes on with the turn that opened before it.
pub(crate) fn opener(mem: &alpaa_memory::Memory, from: u64) -> u64 {
    let mut from = from;
    while mem
        .message(from)
        .is_some_and(|r| crate::resume::is_note(r.kind, &mem.say(from, from + 1).0))
    {
        let floor = from.saturating_sub(BACK);
        let began = (floor..from).rev().find(|&i| {
            mem.message(i).is_some_and(|r| {
                !r.more
                    && matches!(r.kind, Kind::User | Kind::Work)
                    && (i == 0 || mem.message(i - 1).is_none_or(|p| !p.more))
            })
        });
        match began {
            Some(at) => from = at,
            None => break,
        }
    }
    from
}

/// `mem`'s messages from `from` to `end`, each whole (its kind, its pages joined).
fn messages(mem: &alpaa_memory::Memory, from: u64, end: u64) -> Option<Vec<(Kind, String)>> {
    // Allocated: each message whole, its pages joined (kind and text), a few per turn, read
    // once when the turn ends.
    let mut messages: Vec<(Kind, String)> = Vec::new();
    let mut at = from;
    while at < end {
        let first = mem.message(at)?;
        let mut last = at;
        while mem.message(last).is_some_and(|r| r.more) && last + 1 < end {
            last += 1;
        }
        messages.push((first.kind, mem.say(at, last + 1).0));
        at = last + 1;
    }
    Some(messages)
}

/// The turn `messages` make (each whole, in order): None for the turn that answers a review,
/// opened by a report of a1pa's reviewer (`reviewer`: whether a conversation is one), whatever it
/// says (its findings, a failure, an approval it waits for, a later reply).
pub(crate) fn turn_of(
    messages: Vec<(Kind, String)>,
    reviewer: impl Fn(&str) -> bool,
) -> Option<Turn> {
    let (kind, text) = messages.first()?;
    if let Some(r) = said::read(*kind, text)
        && (r.said == Said::Reviewed || reviewer(r.id))
    {
        return None;
    }
    Some(build(messages))
}

/// The turn `messages` make, whatever opened it.
fn build(messages: Vec<(Kind, String)>) -> Turn {
    let mut turn = Turn::default();
    for (kind, text) in messages {
        match kind {
            Kind::User | Kind::Work | Kind::Note => {
                if !turn.asked.is_empty() {
                    turn.asked.push_str("\n\n");
                }
                turn.asked.push_str(kind.tag());
                turn.asked.push_str(": ");
                turn.asked.push_str(&text);
            }
            Kind::Tool => turn.calls.push((text, None)),
            // A result goes to the oldest call still waiting for one: parallel calls are
            // answered in the order they were made.
            Kind::Echo => {
                if let Some(call) = turn.calls.iter_mut().find(|(_, r)| r.is_none()) {
                    call.1 = Some(text);
                }
            }
            Kind::Agent => turn.reply = text,
            _ => {}
        }
    }
    turn
}

/// The reviewer's instruction (English, as every prompt): what the turn was asked, the changes
/// and the commands, the reply's claims, and what to answer.
pub(crate) fn instruction(turn: &Turn) -> String {
    // Allocated: the text sent once, a few kilobytes at most.
    let mut out = String::from(
        "Review, adversarially, the work of the turn below. You are a fresh reviewer: you did not \
         do this work and you see none of its reasoning. Change nothing: read the files, run \
         checks and tests that write nothing, and read their output. Find what does not match \
         what the turn was asked, what is missing, wrong, untested or broken, and check each claim \
         of the reply for real. Reply with a numbered list of findings, the most serious first, \
         each with its file and line and a concrete fix; reply \"No findings.\" when there is \
         none.\n\n\
         What the turn was asked (user: the user's words; work: a report of another chat or a \
         wake-up; note: a1pa's own note):\n\n",
    );
    out.push_str(cut(turn.asked.trim(), WORDS));
    let changes = crate::changes::changes(turn.calls.iter().map(|(c, r)| {
        (
            c.as_str(),
            r.as_deref().is_some_and(crate::changes::went_through),
        )
    }));
    if !changes.is_empty() {
        out.push_str("\n\nWhat the turn changed:\n");
        let mut lines = 0;
        for f in &changes {
            let _ = write!(out, "\n{} (+{} -{})\n", f.path, f.added, f.removed);
            for l in &f.lines {
                if lines >= LINES {
                    break;
                }
                let mark = match l.mark {
                    crate::changes::Mark::Added => '+',
                    crate::changes::Mark::Removed => '-',
                    crate::changes::Mark::Kept => ' ',
                };
                out.push(mark);
                out.push_str(&l.text);
                out.push('\n');
                lines += 1;
            }
        }
        if lines >= LINES {
            out.push_str("(more lines changed: read the files)\n");
        }
    }
    let mut commands = turn
        .calls
        .iter()
        .filter(|(c, _)| matches!(act(c), Act::Command(_)))
        .peekable();
    if commands.peek().is_some() {
        out.push_str(
            "\nThe commands it ran, each with the first and the last line of its result:\n\n",
        );
        for (call, result) in commands.take(COMMANDS) {
            let lines = || {
                result
                    .as_deref()
                    .into_iter()
                    .flat_map(str::lines)
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
            };
            let first = lines().next().unwrap_or("(no result)");
            let last = lines().next_back().filter(|l| *l != first);
            let _ = write!(out, "- {}: {}", cut(call, 300), cut(first, 300));
            if let Some(last) = last {
                let _ = write!(out, " [...] {}", cut(last, 300));
            }
            out.push('\n');
        }
    }
    out.push_str("\nWhat its reply claims:\n\n");
    out.push_str(cut(turn.reply.trim(), WORDS));
    out
}

/// `text` cut to `most` bytes at a character's boundary.
fn cut(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The findings a reviewer's reply numbers: none when its first words say "No findings" (a list
/// of what it checked may follow), else its numbered items at a line's start (a nested list, a
/// code block left out); None when it numbers none and says nothing of the kind.
pub(crate) fn findings(reply: &str) -> Option<usize> {
    let head = reply
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '*', '_']).trim_start())
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    if head
        .get(..11)
        .is_some_and(|h| h.eq_ignore_ascii_case("no findings"))
    {
        return Some(0);
    }
    let mut n = 0;
    let mut fenced = false;
    for line in reply.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced || line.len() - t.len() > 1 {
            continue;
        }
        let t = t.trim_start_matches(['#', '*', '_']).trim_start();
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        let after = &t[digits..];
        if (1..=3).contains(&digits)
            && after.starts_with(['.', ')'])
            && after[1..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || c == '*')
        {
            n += 1;
        }
    }
    (n > 0).then_some(n)
}
