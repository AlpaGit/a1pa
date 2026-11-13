//! `ls`: the conversations, the most recent first, one line each: id, title, where it stands, its
//! last activity. Rooms are listed too, said as such (a `send` writes the user's words there).

use alpaa_engine::TurnState;
use alpaa_engine::command_line::said;
use alpaa_engine::conversations::Meta;
use alpaa_engine::host::Front;
use serde_json::{Value, json};

use super::watch::Watch;
use super::{out, say};

/// Where a conversation stands, for its line: a word for JSON and one for people.
fn state(m: &Meta, watch: &Watch) -> (&'static str, &'static str) {
    let h = watch.heard();
    if m.room.is_some() {
        ("room", said::state_room())
    } else if h.asks.get(&m.id).is_some_and(|a| !a.is_empty())
        || alpaa_engine::questions::waits_for_user(m)
    {
        ("waits", said::state_waits())
    } else if matches!(h.turns.get(&m.id), Some(TurnState::Waiting { .. })) {
        ("waiting", said::state_waiting())
    } else if h.turns.get(&m.id).is_some_and(|t| *t != TurnState::Idle) {
        ("working", said::state_working())
    } else {
        ("rest", said::state_rest())
    }
}

/// Where a conversation stands as its meta says, with no engine to ask: a room, waiting on the
/// user (a question it asked), else at rest.
pub(super) fn at_rest(m: &Meta) -> (&'static str, &'static str) {
    if m.room.is_some() {
        ("room", said::state_room())
    } else if alpaa_engine::questions::waits_for_user(m) {
        ("waits", said::state_waits())
    } else {
        ("rest", said::state_rest())
    }
}

pub(super) fn list(front: &Front, watch: &Watch, json: bool) -> i32 {
    print(front.known_conversations(), |m| state(m, watch), json)
}

/// The conversations of `all` out of the trash, the most recent first, each where `state` says
/// it stands.
pub(super) fn print(
    all: Vec<Meta>,
    state: impl Fn(&Meta) -> (&'static str, &'static str),
    json: bool,
) -> i32 {
    // Allocated: the list kept, out of the trash.
    let mut all: Vec<Meta> = all.into_iter().filter(|m| m.trashed.is_none()).collect();
    all.sort_by_key(|m| std::cmp::Reverse(m.updated));
    if json {
        // Allocated: a value per conversation, once.
        let rows: Vec<Value> = all
            .iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "title": m.title,
                    "state": state(m).0,
                    "updated": m.updated,
                    "folders": m.folders,
                    "launched_by": m.launched_by,
                })
            })
            .collect();
        out(&Value::Array(rows));
        return 0;
    }
    if all.is_empty() {
        say(said::none_yet());
    }
    for m in &all {
        let title = match m.title.trim() {
            "" => said::untitled(),
            t => t,
        };
        let when = chrono::DateTime::from_timestamp_millis(m.updated)
            .map(|t| {
                // Allocated: the date's words, once per line.
                t.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        // Allocated: the line, once per conversation.
        say(&format!("{}  {title}  ({})  {when}", m.id, state(m).1));
    }
    0
}
