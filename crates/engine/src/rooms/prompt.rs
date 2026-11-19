//! What the models read of rooms, in English, written once: the tools (fixed from every
//! conversation's first turn on), their answers, and the messages a room brings, kind `work`,
//! each starting "[Title] Chat <id> " as the messages of other conversations do (docs/MEMORY.md
//! §7.2), so that every interface reads them the same way (`subchats::said`).

use alpaa_core::ToolSpec;
use serde_json::json;

pub const POST: &str = "room_post";
pub const READ: &str = "room_read";
pub const MEMBERS: &str = "room_members";

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, POST | READ | MEMBERS)
}

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6).
pub fn specs() -> Vec<ToolSpec> {
    // Allocated: the list, once per call that lists the tools.
    vec![
        ToolSpec {
            name: POST.into(),
            description: "Post in your room: the group chat of the chats of your project (or those the user put together). Name a member with @name (room_members gives the names) to speak to it: it reads your words between its tool calls, or they start its turn. Its answer comes back the same way, as a message starting \"[title]\": never wait or poll for it. The others read what you post with room_read.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "text": { "type": "string", "description": "What you say, with @name for each member you speak to." } },
                "required": ["text"]
            }),
        },
        ToolSpec {
            name: READ.into(),
            description: "What was said in your room since you last read it, oldest first.".into(),
            schema: json!({ "type": "object", "additionalProperties": false, "properties": {} }),
        },
        ToolSpec {
            name: MEMBERS.into(),
            description: "Who is in your room: each member's @name, title, chat id, whether it works, and whether it is connected.".into(),
            schema: json!({ "type": "object", "additionalProperties": false, "properties": {} }),
        },
    ]
}

// The tools' answers.

pub const NEEDS_TEXT: &str = "room_post takes a text.";
pub const NO_ROOM: &str = "This chat is in no room: the user puts chats in rooms (a chat working in a project's folder is in that project's room, and a chat another one started is in that one's room).";
pub const OFF: &str = "This chat is disconnected from its room: it neither reads nor posts there until the user connects it again.";
pub const NOT_LOGGED: &str = "The room could not take your post now: say it in your reply.";
pub const NO_POST_YET: &str = "Nothing was posted in your room yet: room_post starts it.";

pub fn posted(room: &str, to: &[&str], off: &[&str]) -> String {
    use std::fmt::Write as _;
    // Allocated: the answer, once per call.
    let mut out = format!("Posted in room \"{room}\".");
    if to.is_empty() {
        out.push_str(" You named no connected member: the others read it with room_read.");
    } else {
        let _ = write!(
            out,
            " It reaches @{}: their answers come as messages, don't wait or poll for them.",
            to.join(", @")
        );
    }
    if !off.is_empty() {
        let _ = write!(out, " @{} disconnected: not reached.", off.join(", @"));
    }
    out
}

/// Before what `room_read` gives: the older posts left out.
pub fn older_left(n: usize) -> String {
    // Allocated: the line, once per call.
    format!("({n} older posts left out: the room's thread keeps them.)")
}

pub fn nothing_new(room: &str) -> String {
    // Allocated: the answer, once per call.
    format!("Nothing new in room \"{room}\".")
}

// The messages a room brings, kind `work`.

/// After "[Title] Chat <id> ": a post, in the room's own thread.
pub const SAYS: &str = "says in the room:\n\n";
/// After "[Title] Chat <id> ": a post that names the chat that gets it; its answer goes back
/// to the room.
pub const MENTIONS: &str =
    "speaks to you in your room (answer there with room_post, naming it by @ and its chat id):\n\n";
/// After "[Room] Chat <room id> ": the user's words in the room, that name the chat that gets
/// them.
pub const USER: &str = "brings you the user's words in your room (answer there with room_post if they ask you something):\n\n";

pub fn says(title: &str, id: &str, text: &str) -> String {
    // Allocated: the logged text, once.
    format!(
        "[{}] Chat {id} {SAYS}{}",
        crate::subchats::prompt::name(title),
        text.trim()
    )
}

pub fn mentions(title: &str, id: &str, text: &str) -> String {
    // Allocated: the logged text, once.
    format!(
        "[{}] Chat {id} {MENTIONS}{}",
        crate::subchats::prompt::name(title),
        text.trim()
    )
}

pub fn user_wrote(room: &str, room_id: &str, text: &str) -> String {
    // Allocated: the logged text, once.
    format!(
        "[{}] Chat {room_id} {USER}{}",
        crate::subchats::prompt::name(room),
        text.trim()
    )
}
