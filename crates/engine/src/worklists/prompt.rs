//! What the models read of work lists, in English, written once: the tools (fixed from every
//! conversation's first turn on), their answers, each bounded in bytes (an agent gets its item,
//! never the whole list), the task of an item's chat, and the few lines each turn of a chat tied
//! to a list reads after the view (its item and its state, never in the system prompt, never
//! logged).

use std::borrow::Cow;
use std::fmt::Write as _;

use alpaa_core::ToolSpec;
use serde_json::json;

use super::list::{Item, List, Phase, State};

pub const NEXT: &str = "next_item";
pub const GET: &str = "get_item";
pub const CLAIM: &str = "claim_item";
pub const UPDATE: &str = "update_item";
pub const ADD: &str = "add_item";
pub const HANDOFF: &str = "handoff";
pub const ASK: &str = "ask_user";

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, NEXT | GET | CLAIM | UPDATE | ADD | HANDOFF | ASK)
}

/// The most an answer holds: an item whole, the list's rules and handoff each cut at `PART`.
pub const MOST: usize = 12_000;
/// The most of a list's rules, of its handoff, of an item's notes, an answer holds.
pub const PART: usize = 3_000;

/// A title in the block each turn reads: short, the turn pays for it each time.
const TITLE: usize = 200;

/// What each tool's words end with in a conversation that began with them (`scoped`,
/// `conversations::SCOPED_TOOLS`): a model took `add_item` for a task list of its own.
const ONLY: &str = " Only for a work list the user launched, never for a list of your own steps.";

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6). `scoped`:
/// their words say they serve only a list the user launched; a conversation that began before
/// keeps its own words.
pub fn specs(scoped: bool) -> Vec<ToolSpec> {
    let list = json!({ "type": "string", "description": "A work list's id; leave it out for the list your chat works on." });
    let item = json!({ "type": "integer", "description": "An item's number in its list." });
    // Allocated: a tool's words are owned by its spec; the scoped ones once more, joined.
    let said = |words: &str| -> String {
        if scoped {
            format!("{words}{ONLY}")
        } else {
            words.to_string()
        }
    };
    // Allocated: the list, once per call that lists the tools.
    vec![
        ToolSpec {
            name: NEXT.into(),
            description: said(
                "The next item of a work list free to take: to do, held by no chat, waiting for no unfinished item. With the list's rules and its last handoff. It takes nothing: claim_item does.",
            ),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "list": list }
            }),
        },
        ToolSpec {
            name: GET.into(),
            description: said(
                "One item of a work list: its texts, state, holder and the items it waits for; its notes and questions with notes: true.",
            ),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "item": item, "list": list, "notes": { "type": "boolean" } },
                "required": ["item"]
            }),
        },
        ToolSpec {
            name: CLAIM.into(),
            description: said(
                "Take an item of a work list for this chat: the one you name, else the next free one. Two chats never hold the same item: one another chat holds is refused.",
            ),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "item": item, "list": list }
            }),
        },
        ToolSpec {
            name: UPDATE.into(),
            description: said(
                "Keep your item up to date: its state (doing; done once what its \"done when\" says holds; todo to give it back; dropped, with a note saying why) and a note on what matters later. a1pa reviews an item marked done, then marks it verified.",
            ),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "item": item,
                    "state": { "type": "string", "enum": ["doing", "done", "todo", "dropped"] },
                    "note": { "type": "string", "description": "A short note: what was found, decided or left." },
                    "list": list
                },
                "required": ["item"]
            }),
        },
        ToolSpec {
            name: ADD.into(),
            description: said(
                "Add an item to a work list, for work you find outside your own: a title, what to do, and when it is done. after names the items it waits for.",
            ),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "title": { "type": "string", "description": "A few words naming it." },
                    "what": { "type": "string", "description": "What to do: everything a chat that knows nothing else needs." },
                    "done_when": { "type": "string", "description": "What holds once it is done." },
                    "after": { "type": "array", "items": { "type": "integer" } },
                    "list": list
                },
                "required": ["title"]
            }),
        },
        ToolSpec {
            name: HANDOFF.into(),
            description: said(
                "Write the work list's handoff: where the work stands, what comes next, what to watch for. Only the latest is kept; the next chat that takes an item reads it.",
            ),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "text": { "type": "string" }, "list": list },
                "required": ["text"]
            }),
        },
        ToolSpec {
            name: ASK.into(),
            description: said(
                "Ask the user what only they can decide about your item: it reaches them as a card with your recommendation, beside the list, and their answer comes back to you as a message. Never wait for it: apply your recommendation and go on, or go on with what does not depend on it.",
            ),
            schema: json!({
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
                                "label": { "type": "string" },
                                "detail": { "type": "string" },
                                "recommended": { "type": "boolean" }
                            },
                            "required": ["label"]
                        },
                        "description": "The choices, your recommended one first; none for an answer in the user's own words."
                    },
                    "blocks": { "type": "boolean", "description": "You wait for its answer before the action that depends on it (one that reaches outside or can't be undone)." },
                    "item": item,
                    "list": list
                },
                "required": ["question"]
            }),
        },
    ]
}

/// `text` within `most` bytes, cut at a character's boundary, with a word that says where the
/// rest is; whole when it fits.
pub(crate) fn within<'a>(text: &'a str, most: usize, rest: &str) -> Cow<'a, str> {
    let text = text.trim();
    if text.len() <= most {
        return Cow::Borrowed(text);
    }
    let mut cut = most;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    // Allocated: the text cut, once per answer.
    Cow::Owned(format!(
        "{}\n[... {} more bytes: {rest}]",
        &text[..cut],
        text.len() - cut
    ))
}

/// An item's text as an answer gives it: within `PART`, the rest with `get_item`.
fn part(text: &str) -> Cow<'_, str> {
    within(text, PART, "the rest with get_item")
}

/// An item as a tool says it: its number, title, state, holder, texts and what it waits for.
pub(crate) fn item_words(list: &List, i: &Item) -> String {
    // Allocated: the answer's lines, once per call.
    let mut out = format!(
        "Item {} of work list \"{}\" (list {}): {}\nState: {}",
        i.id,
        part(&list.title),
        list.id,
        part(&i.title),
        i.state.word()
    );
    match &i.review {
        Phase::Running(_) => out.push_str(" (a1pa's reviewer reads its work)"),
        Phase::Answering => out.push_str(" (its review's findings are being answered)"),
        Phase::Stopped => out.push_str(" (its review was stopped before it ended)"),
        Phase::None => {}
    }
    out.push('\n');
    if let Some(h) = &i.holder {
        let _ = writeln!(out, "Held by chat {h}");
    }
    if !i.after.is_empty() {
        out.push_str("Waits for:");
        for a in &i.after {
            let state = list.item(*a).map_or("gone", |x| x.state.word());
            let _ = write!(out, " {a} ({state})");
        }
        out.push('\n');
    }
    if !i.what.is_empty() {
        let _ = write!(out, "\nWhat:\n{}\n", part(&i.what));
    }
    if !i.done_when.is_empty() {
        let _ = write!(out, "\nDone when:\n{}\n", part(&i.done_when));
    }
    out
}

/// The list's rules and last handoff, each within `PART`, as `next_item` and an item's task say
/// them.
pub(crate) fn list_words(list: &List) -> String {
    // Allocated: the lines, once per call.
    let mut out = String::new();
    match list.rules.trim() {
        "" => out.push_str("\nRules: the project's instructions file.\n"),
        rules => {
            let _ = write!(
                out,
                "\nRules:\n{}\n",
                within(rules, PART, "the user's list in a1pa holds the rest")
            );
        }
    }
    if let Some(h) = &list.handoff {
        let _ = write!(
            out,
            "\nLast handoff:\n{}\n",
            within(&h.text, PART, "ask the user for the rest")
        );
    }
    out
}

/// An item's notes and questions, the latest first within `PART`, the others counted.
pub(crate) fn notes_words(i: &Item) -> String {
    // Allocated: the lines, once per call.
    let mut out = String::new();
    let mut left = PART;
    let mut skipped = 0;
    for (k, n) in i.notes.iter().rev().enumerate() {
        let by = n.by.as_deref().map_or("the user", |_| "a chat");
        // The newest notes first, each cut to the room left; once the room is gone, the older
        // ones are counted.
        if left < 64 {
            skipped = i.notes.len() - k;
            break;
        }
        // Allocated: one note, then added to the answer.
        let line = format!("- {by}: {}\n", within(&n.text, left - 32, "cut"));
        left = left.saturating_sub(line.len());
        out.insert_str(0, &line);
    }
    if !out.is_empty() || skipped > 0 {
        out.insert_str(0, "\nNotes:\n");
    }
    if skipped > 0 {
        let _ = writeln!(out, "[{skipped} older notes left out]");
    }
    for q in &i.asked {
        let answer = q.answer.as_deref().unwrap_or("not answered yet");
        let _ = writeln!(out, "Asked the user: {}\nAnswer: {answer}", q.text.trim());
    }
    out
}

/// The task of an item's chat, after the head every child's first message has.
pub(crate) fn task(list: &List, i: &Item) -> String {
    // Allocated: the task, once per chat started.
    let mut out = item_words(list, i);
    out.push_str(&list_words(list));
    out.push_str(TASK_END);
    out
}

/// What a1pa's reviewer of an item's work reads of the item, after its task: the item, its "done
/// when" among it (an item an agent took mid-conversation has it nowhere else), and the user's
/// answers to its questions.
pub(crate) fn for_review(list: &List, i: &Item) -> String {
    // Allocated: the lines, once per review.
    let mut out = String::from(
        "The work was for this item of a work list: check that its \"done when\" holds.\n\n",
    );
    out.push_str(&item_words(list, i));
    for q in &i.asked {
        if let Some(answer) = &q.answer {
            let _ = writeln!(out, "Asked the user: {}\nAnswer: {answer}", q.text.trim());
        }
    }
    out
}

/// What the chat at work on item `n` of `list` is told when the user changes its texts (its title,
/// what to do, when it is done): the item as it reads now, each text within `PART`.
pub(crate) fn changed(list: &List, n: u32, [title, what, done_when]: [&String; 3]) -> String {
    // Allocated: the message, once per change.
    let mut out = format!(
        "[Work list] The user changed item {n} of work list \"{}\" (list {}), which you hold. Work on it as it reads now:\n\nTitle: {}\n",
        part(&list.title),
        list.id,
        part(title)
    );
    if !what.trim().is_empty() {
        let _ = write!(out, "\nWhat:\n{}\n", part(what));
    }
    if !done_when.trim().is_empty() {
        let _ = write!(out, "\nDone when:\n{}\n", part(done_when));
    }
    out
}

/// How an item's chat works, at the end of its task.
pub const TASK_END: &str = "\nYou hold this item. Keep it up to date with update_item: a note when something matters, state done once its \"done when\" holds. add_item for work you find outside it; ask_user for what only the user can decide; handoff before you end. a1pa reviews your work once you mark it done.";

/// What the turn of a chat tied to a list reads after the view: its items and their states (the
/// coordinator, the list's counts). Short: it is written again each turn. None: no list.
pub(crate) fn block(lists: &[List], id: &str) -> Option<String> {
    // Allocated: the block, once per turn.
    let mut out = String::new();
    for l in lists.iter().filter(|l| !l.trashed) {
        for i in l.held_by(id) {
            let _ = writeln!(
                out,
                "Work list \"{}\" (list {}): you hold item {}, \"{}\", {}. Keep it up to date with update_item (state done once its \"done when\" holds, a note on what matters); add_item for work outside it; handoff before you end.",
                within(&l.title, TITLE, "get_item"),
                l.id,
                i.id,
                within(&i.title, TITLE, "get_item"),
                i.state.word()
            );
        }
        if l.coordinator.as_deref() == Some(id) {
            let c = l.counts();
            let _ = writeln!(
                out,
                "This chat coordinates work list \"{}\" (list {}): {} to do, {} doing, {} done, {} verified. a1pa {} a chat for each free item and reviews its work: never start one for an item yourself. add_item, update_item and handoff keep the list.",
                within(&l.title, TITLE, "get_item"),
                l.id,
                c[State::Todo as usize],
                c[State::Doing as usize],
                c[State::Done as usize],
                c[State::Verified as usize],
                if l.running {
                    "starts"
                } else {
                    "is paused; started, it starts"
                }
            );
        }
    }
    (!out.is_empty()).then(|| {
        out.push('\n');
        out
    })
}

// The tools' answers.

pub const NO_LIST: &str = "This chat works on no work list: pass list, a work list's id.";
pub const NO_FREE: &str =
    "No item is free to take now: every one is held, finished, or waits for another.";
pub const NEEDS_ITEM: &str = "This tool takes item, an item's number in its list.";
pub const NEEDS_TITLE: &str = "add_item takes a title.";
pub const NEEDS_TEXT: &str = "handoff takes a text.";
pub const VERIFIED_IS_A1PA: &str =
    "verified is a1pa's to set, once its reviewer read the work: mark the item done.";
pub const NOT_YOURS: &str = "That item is not this chat's: claim_item takes it first.";
pub const HANDED: &str = "Handoff kept: the next chat that takes an item reads it.";

pub fn no_list(id: &str, here: &[(String, String)]) -> String {
    // Allocated: the answer, once per call.
    let mut out = format!("No work list {id}.");
    if !here.is_empty() {
        out.push_str(" The lists here:");
        for (lid, title) in here {
            let _ = write!(out, " {lid} (\"{title}\")");
        }
    }
    out
}

pub fn which_list(here: &[(String, String)]) -> String {
    // Allocated: the answer, once per call.
    let mut out = String::from("Several work lists are here: pass list, one of");
    for (lid, title) in here {
        let _ = write!(out, " {lid} (\"{title}\")");
    }
    out
}

pub fn no_item(n: u32) -> String {
    // Allocated: the answer, once per call.
    format!("No item {n} in this list: next_item gives a free one.")
}

pub fn held(n: u32, by: &str) -> String {
    // Allocated: the answer, once per call.
    format!("Item {n} is held by chat {by}: next_item gives a free one.")
}

pub fn not_free(n: u32, state: State) -> String {
    // Allocated: the answer, once per call.
    format!("Item {n} is {}: next_item gives a free one.", state.word())
}

pub fn claimed(list: &List, i: &Item) -> String {
    // Allocated: the answer, once per call.
    let mut out = format!("You hold item {} now.\n", i.id);
    out.push_str(&item_words(list, i));
    out.push_str(&list_words(list));
    within(&out, MOST, "get_item gives the item").into_owned()
}

/// A chat changes the state of an item it does not hold only once it holds it.
pub fn claim_first(n: u32) -> String {
    // Allocated: the answer, once per call.
    format!("Take item {n} with claim_item before you change its state; a note needs no claim.")
}

pub fn updated(n: u32, state: State) -> String {
    // Allocated: the answer, once per call.
    match state {
        State::Done => {
            format!("Item {n} marked done: a1pa reviews its work, then marks it verified.")
        }
        s => format!("Item {n}: {}.", s.word()),
    }
}

pub fn added(n: u32) -> String {
    // Allocated: the answer, once per call.
    format!("Added item {n}.")
}
