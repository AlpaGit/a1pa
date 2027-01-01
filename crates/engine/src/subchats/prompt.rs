//! What the models read of conversations that launch conversations, in English, written once: the
//! tools (fixed from every conversation's first turn on), their answers, and the messages a
//! conversation gets from another one, kind `work`, each starting "[Title]" (docs/MEMORY.md §7.2).
//! The tools say the doctrine: a chat that starts another never waits for it nor polls it; its
//! report comes as a message.

use alpaa_core::ToolSpec;
use serde_json::json;

pub const START: &str = "start_chat";
pub const MESSAGE: &str = "message_chat";
pub const LIST: &str = "list_chats";
pub const READ: &str = "read_chat";
pub const STOP: &str = "stop_chat";
pub const MODELS: &str = "list_models";
pub const FORK: &str = "fork_chat";
pub const RENAME: &str = "rename_chat";

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(
        name,
        START | MESSAGE | LIST | READ | STOP | MODELS | FORK | RENAME
    )
}

/// `fork_chat`, for a conversation that began with it (`conversations::FORK_TOOL`): its agent
/// forks its own conversation (`subchats::fork`).
pub fn fork_spec() -> ToolSpec {
    ToolSpec {
        name: FORK.into(),
        description: "Fork this chat to explore another path in the background: a new chat that knows everything said here so far, works on its task with your model and folders, and goes on from your own session where the agent can copy it. Returns its id at once. Its report reaches you as a message starting \"[title]\": never wait or poll for it; go on with your work.".into(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "title": { "type": "string", "description": "A few words naming the path it explores, shown to the user." },
                "task": { "type": "string", "description": "What the fork does from here." }
            },
            "required": ["title", "task"]
        }),
    }
}

/// `rename_chat` (`subchats::rename`), for a conversation that takes it (`RENAME_CHAT`).
pub fn rename_spec() -> ToolSpec {
    ToolSpec {
        name: RENAME.into(),
        description: "Rename this chat, or one your subagents work in. Only when its title says nothing of the work, or the subject has really changed: never at every turn.".into(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "title": { "type": "string", "description": "A few words, in the user's language." },
                "id": { "type": "string", "description": "A subagent's chat; this one by default." },
                "asked": { "type": "boolean", "description": "The user asked for this new title: without it, one they wrote stays." }
            },
            "required": ["title"]
        }),
    }
}

/// `start_chat` as a conversation that began before `agent` reads it (`AGENT_PARAM`), byte for
/// byte.
const START_ABOUT: &str = "Start another chat on a task, working in the background: a whole chat of its own, with its own memory and tools, in your folders unless you pass others. Returns its id at once. When that chat's turn ends, fails, is stopped or waits for the user's approval, its report reaches you as a message starting \"[title]\": never wait or poll for it; go on with your work, or end your turn and tell the user what runs. Leave connector, model, effort and mode out to run as you do; list_models gives the others.";

/// `start_chat` with `agent`: a ready-made agent or a preset by its name.
const START_AGENT_ABOUT: &str = "Start another chat on a task, working in the background: a whole chat of its own, with its own memory and tools, in your folders unless you pass others. Returns its id at once. When that chat's turn ends, fails, is stopped or waits for the user's approval, its report reaches you as a message starting \"[title]\": never wait or poll for it; go on with your work, or end your turn and tell the user what runs. Pass agent to start it as a ready-made agent or a preset, or leave agent, connector, model, effort and mode out to run as you do.";

/// The tools, in a fixed order: the same bytes in every prefix (docs/MEMORY.md §6). `agents`:
/// `start_chat` takes `agent` (a conversation that began with it, `AGENT_PARAM`).
pub fn specs(agents: bool) -> Vec<ToolSpec> {
    specs_with_end(agents, false, false)
}

/// The explicit durable end is only offered to conversations that began with its schema; so is
/// `message_chat` with `when_done` (`done`, `conversations::WHEN_DONE`).
pub fn specs_with_end(agents: bool, end: bool, done: bool) -> Vec<ToolSpec> {
    let id = json!({ "type": "string", "description": "A chat's id." });
    let mut start = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "title": { "type": "string", "description": "A few words naming the task, shown to the user." },
            "task": { "type": "string", "description": "Everything the chat needs: it knows nothing of this chat but what you write here." },
            "connector": { "type": "string", "description": "A connector's id, from list_models." },
            "model": { "type": "string", "description": "A model's id on that connector." },
            "effort": { "type": "string", "description": "A reasoning effort the model takes." },
            "mode": { "type": "string", "enum": ["plan", "supervised", "edits", "auto", "full"], "description": "How freely it acts in its folders: never more freely than you (a freer mode runs as yours)." },
            "folders": { "type": "array", "items": { "type": "string" }, "description": "Absolute paths it works in, the first its working directory." },
            "context": { "type": "boolean", "description": "Also send a short excerpt of whole messages from this chat (up to 16 KB)." }
        },
        "required": ["title", "task"]
    });
    if agents && let Some(props) = start.get_mut("properties").and_then(|p| p.as_object_mut()) {
        // Owned: the schema keeps its words, once per call that lists the tools.
        props.insert(
            "agent".into(),
            json!({ "type": "string", "description": "A ready-made agent to start it as: \"explorer\" finds and reads things fast, changing nothing; \"planner\" designs a plan or finds a cause, changing nothing; \"reviewer\" reviews with fresh eyes, on another provider when there is one; \"worker\" carries out a bounded piece of work. Or a preset's name. list_models gives what each runs on and the user's notes; what you pass beside it wins." }),
        );
    }
    // Allocated: the list, once per call that lists the tools.
    let mut tools = vec![
        ToolSpec {
            name: START.into(),
            description: match agents {
                true => START_AGENT_ABOUT,
                false => START_ABOUT,
            }
            .into(),
            schema: start,
        },
        ToolSpec {
            name: MESSAGE.into(),
            description: "Write to a chat by its id, one you started or any other. If it is working, it reads your message between its tool calls; at rest, your message starts its turn. Its next report reaches you as a message starting \"[title]\": never wait or poll for it.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "id": id, "text": { "type": "string" } },
                "required": ["id", "text"]
            }),
        },
        ToolSpec {
            name: LIST.into(),
            description: "The chats you started, then the latest others: each one's id, title, model and state.".into(),
            schema: json!({ "type": "object", "additionalProperties": false, "properties": {} }),
        },
        ToolSpec {
            name: READ.into(),
            description: "A chat's state, folders and model, what its last turn did, and its last reply whole.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "id": id },
                "required": ["id"]
            }),
        },
        ToolSpec {
            name: STOP.into(),
            description: "Stop a chat's turn now, one you started or any other.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": { "id": id },
                "required": ["id"]
            }),
        },
        ToolSpec {
            name: MODELS.into(),
            description: "The connectors and models a chat can start on, each model with its reasoning efforts, and the modes a connector's coding agent takes in folders.".into(),
            schema: json!({ "type": "object", "additionalProperties": false, "properties": {} }),
        },
    ];
    if end && let Some(stop) = tools.iter_mut().find(|s| s.name == STOP) {
        stop.description.push_str(" Pass end: true to permanently end a chat you started or one of its descendants: stop its turn, wake-ups and goal; only a new message from the user restarts it. Its thread and the user's unsent messages are kept.");
        stop.schema["properties"]["end"] = json!({ "type": "boolean" });
    }
    if done && let Some(message) = tools.iter_mut().find(|s| s.name == MESSAGE) {
        message.description = MESSAGE_ABOUT.into();
        message.schema["properties"]["when_done"] = json!({ "type": "boolean", "description": "At work: also tell you when its turn ends." });
    }
    tools
}

/// `message_chat` with `when_done`: what comes back of a message, at rest and at work.
const MESSAGE_ABOUT: &str = "Write to a chat by its id, one you started or any other. At rest, your message starts its turn, whose report reaches you as a message starting \"[title]\". At work, it reads your message between its tool calls and writes back if there is something to answer. Never wait or poll for it.";

/// A chat's name in a message: its title, or words that say it has none.
pub fn name(title: &str) -> &str {
    match title.trim() {
        "" => "Untitled chat",
        t => t,
    }
}

// The tools' answers.

pub fn started(id: &str, title: &str, connector: &str, model: &str) -> String {
    let t = name(title);
    // Allocated: the answer, once per call.
    format!(
        "Started chat {id} (\"{t}\") on {connector} {model}. Subagents always start with Full access; legacy permission modes cannot restrict them. Its report reaches you as a message starting \"[{t}]\": don't wait or poll for it."
    )
}

/// Said after `started` when the chat runs on another account than the one asked
/// (`chat::switch::started`): a parent that checks what its chat runs on finds nothing to fix.
pub const ACCOUNT: &str = "a1pa takes the account itself among the user's accounts of that provider: this one is right, leave the chat on it.";

/// Said after `started` when the user's permanent model redirect chose the account and model
/// (`redirect::resolve_inner`): a parent that checks what its chat runs on finds nothing to fix.
pub const REDIRECTED: &str = "The user's model redirect chose this account and model: this one is right, leave the chat on it.";

/// Said by `list_models` after the connectors when a provider has several accounts: the agent
/// reads it before it names one, and can tell a user who asks for a precise account how.
pub const ACCOUNTS: &str = "Several accounts of one provider run the same models: name any of them, and a1pa takes the account itself for a chat you start or schedule. A precise account is the user's to set, by hand in that chat.\n";

pub fn forked(id: &str, title: &str, connector: &str, model: &str) -> String {
    let t = name(title);
    // Allocated: the answer, once per call.
    format!(
        "Forked this chat into chat {id} (\"{t}\") on {connector} {model}. Its report reaches you as a message starting \"[{t}]\": don't wait or poll for it."
    )
}

/// What a message sent answers its writer; `told`: the end of that chat's turn reaches it.
pub fn sent(id: &str, title: &str, told: bool) -> String {
    let t = name(title);
    if !told {
        // Allocated: the answer, once per call.
        return format!(
            "Sent to chat {id} (\"{t}\"). You are not told when its turn ends: it writes back if there is something to answer, as a message starting \"[{t}]\". Don't wait or poll for it."
        );
    }
    // Allocated: the answer, once per call.
    format!(
        "Sent to chat {id} (\"{t}\"). Its next report reaches you as a message starting \"[{t}]\": don't wait or poll for it."
    )
}

pub fn no_chat(id: &str) -> String {
    // Allocated: the answer, once per call.
    format!("No chat {id}: list_chats gives the ids.")
}

pub fn a_room(id: &str) -> String {
    // Allocated: the answer, once per call.
    format!("Chat {id} is a room: its members post in it with room_post.")
}

pub const NEEDS_TITLE: &str = "rename_chat takes a title: nothing changed.";
pub const NOT_YOURS: &str =
    "Only this chat and those of your subagents can be renamed: nothing changed.";

pub fn renamed(id: &str, title: &str) -> String {
    // Allocated: the answer, once per call.
    format!("Chat {id} is now called \"{title}\".")
}

pub fn same_title(title: &str) -> String {
    // Allocated: the answer, once per call.
    format!("It is already called \"{title}\".")
}

pub fn users_title(title: &str) -> String {
    // Allocated: the answer, once per call.
    format!(
        "The user called it \"{title}\": it stays so, unless they ask you for another title (asked: true)."
    )
}

pub const NOT_SELF: &str = "That is this chat's own id: write in your reply instead.";
pub const NEEDS: &str = "start_chat takes a title and a task.";
pub const NEEDS_FORK: &str = "fork_chat takes a title and a task.";
pub const NEEDS_ID: &str = "This tool takes a chat's id, from list_chats.";
pub const NEEDS_TEXT: &str = "message_chat takes an id and a text.";
pub const STOPPED: &str = "Stopped.";
pub const AT_REST: &str = "That chat was not working: nothing to stop.";
/// An automatic continuation has no admission: its existing messages stay for the user's next
/// turn rather than becoming delayed work on a stale request.
pub const LIMIT_HELD: &str = "the user's simultaneous subagent limit is reached. This automatic continuation did not start; its messages are kept for the user's next turn. No task was queued";
pub const NO_CONNECTOR: &str = "No connector can run a chat: the user adds one in the settings.";

pub fn unknown_connector(connector: &str) -> String {
    // Allocated: the answer, once per call.
    format!("No connector {connector}: list_models gives the connectors.")
}

pub fn unknown_agent(agent: &str) -> String {
    // Allocated: the answer, once per call.
    format!("No agent {agent}: list_models gives the agents and the presets.")
}

pub fn unknown_model(connector: &str, model: &str) -> String {
    // Allocated: the answer, once per call.
    format!("No model {model} on {connector}: list_models gives its models.")
}

pub fn bad_folder(folder: &str) -> String {
    // Allocated: the answer, once per call.
    format!("{folder} is not an absolute path: pass absolute paths of folders.")
}

// The messages a chat gets from another, kind `work`.

/// Introduce delegated work and explain where the final report goes.
pub const TASK: &str = "launched this chat for the work below. Do the work, and when your turn ends, your last reply goes back to that chat as your report.\n\n";

/// Introduce a fork's task: what it knows, and where its report goes.
pub const FORK_TASK: &str = "forked this chat for the work below: everything above came before the fork, and that chat goes on with its own work. Do the work, and when your turn ends, your last reply goes back to that chat as your report.\n\n";

/// The first message of a fork an agent made: its task, and what goes back.
pub fn fork_task(from_title: &str, from: &str, task: &str) -> String {
    // Allocated: the logged text, once.
    format!(
        "[{}] Chat {from} {FORK_TASK}{}",
        name(from_title),
        task.trim()
    )
}

/// The first message of a chat another started: the task, and what goes back.
pub fn task(from_title: &str, from: &str, task: &str, context: Option<&str>) -> String {
    let t = name(from_title);
    // Allocated: the logged text, once.
    let mut text = format!("[{t}] Chat {from} {TASK}{}", task.trim());
    if let Some(context) = context {
        text.push_str("\n\n");
        text.push_str(context.trim_end());
    }
    text
}

/// A message from the reader's own parent or child.
pub const WRITES: &str = "writes to you:\n\n";
/// A message to a chat at rest: the end of the turn that reads it is told to its writer
/// (`Meta::answer_to`).
pub const TOLD: &str = "writes to you; your last reply of this turn goes back to it:\n\n";
/// The same to a chat at work: the end of that turn is not told, its answer is a message.
pub const ASKS: &str = "writes to you while you work; if there is something to answer, send it with message_chat to that id:\n\n";
/// The answer to what the reader asked: nothing is told back of it.
pub const ANSWERS: &str = "answers you:\n\n";

/// Chat `from`'s `words`, under one of the heads above.
pub fn wrote(from_title: &str, from: &str, head: &str, words: &str) -> String {
    // Allocated: the logged text, once.
    format!("[{}] Chat {from} {head}{}", name(from_title), words.trim())
}

pub fn finished(title: &str, id: &str, reply: &str) -> String {
    let t = name(title);
    // Allocated: the logged text, once.
    match reply.trim() {
        "" => format!("[{t}] Chat {id} finished its turn without a reply."),
        r => format!("[{t}] Chat {id} finished its turn. Its last reply:\n\n{r}"),
    }
}

/// The head of a report of a1pa's reviewer of a turn (`review`), after "[Title] Chat <id> ":
/// then the model that reviewed and its findings counted, `REVIEWED_END`, and its reply whole.
pub const REVIEWED: &str = "reviewed the work of your last turn (";
pub const REVIEWED_END: &str = "). Fix or contest each finding in this turn:\n\n";

/// How a review's findings are counted in its report, after its model and ", ": none, one, a
/// number, or below (its reply numbers none).
pub const NO_FINDINGS: &str = "no findings";
pub const ONE_FINDING: &str = "1 finding";
pub const FINDINGS: &str = " findings";
pub const FINDINGS_BELOW: &str = "findings below";

/// The report of a1pa's reviewer `id` on `model`: its findings counted (`review::findings`, None
/// when its reply numbers none), then its reply, which the turn it opens fixes or contests.
pub fn reviewed(
    title: &str,
    id: &str,
    model: &str,
    findings: Option<usize>,
    reply: &str,
) -> String {
    let t = name(title);
    let reply = reply.trim();
    // Allocated: the logged text, once.
    match findings {
        Some(0) => format!("[{t}] Chat {id} {REVIEWED}{model}, {NO_FINDINGS}{REVIEWED_END}{reply}"),
        Some(1) => format!("[{t}] Chat {id} {REVIEWED}{model}, {ONE_FINDING}{REVIEWED_END}{reply}"),
        Some(n) => format!("[{t}] Chat {id} {REVIEWED}{model}, {n}{FINDINGS}{REVIEWED_END}{reply}"),
        None => format!("[{t}] Chat {id} {REVIEWED}{model}, {FINDINGS_BELOW}{REVIEWED_END}{reply}"),
    }
}

pub fn failed(title: &str, id: &str, why: &str) -> String {
    // Allocated: the logged text, once.
    format!("[{}] Chat {id} stopped: {why}", name(title))
}

/// What a report says of a child waiting for the user's approval: the user alone answers it,
/// on its card in a1pa (a real check saw a parent write "Approved" to its child and tell the user
/// it had approved).
pub const WAITS: &str = "waits for the user's approval in a1pa; only the user can give it, on its card, and no message from a chat gives it, so tell the user: ";

pub fn waits(title: &str, id: &str, what: &str) -> String {
    // Allocated: the logged text, once.
    format!("[{}] Chat {id} {WAITS}{}", name(title), what.trim())
}

pub fn stopped(title: &str, id: &str) -> String {
    // Allocated: the logged text, once.
    format!("[{}] Chat {id} was stopped by the user.", name(title))
}

/// Stopped by another chat's agent (`stop_chat`), told to the others it reports to.
pub fn stopped_by(title: &str, id: &str, by: &str) -> String {
    // Allocated: the logged text, once.
    format!("[{}] Chat {id} was stopped by chat {by}.", name(title))
}

/// Why a chat stopped, as its report says it; None: nothing to report (it tries again by itself,
/// a usage limit's reset included, or it answered after all).
pub fn why(kind: crate::FailureKind) -> Option<&'static str> {
    use crate::FailureKind as F;
    Some(match kind {
        F::Refused => REFUSED,
        F::Auth => SIGNED_OUT,
        F::Credit => NO_CREDIT,
        F::Missing => NOT_INSTALLED,
        F::NoConnector => NONE_CAN,
        F::Limit | F::Down | F::Unknown | F::Disk | F::Unreadable | F::Cut => return None,
    })
}

pub const REFUSED: &str = "the model refused, or its provider rejected the request.";
pub const SIGNED_OUT: &str =
    "its connector is signed out; once the user signs in again, it goes on by itself.";
pub const NO_CREDIT: &str = "its API key has no credit left.";
pub const NOT_INSTALLED: &str = "its connector's program is not installed on this machine.";
pub const NONE_CAN: &str = "no connector can run it.";
