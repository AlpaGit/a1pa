//! What a turn's tool calls did, said in one calm line ("4 files read, 2 files changed,
//! 1 command"), the same in every interface. Read from the calls as they are logged
//! (docs/CONNECTORS.md §6.6: `tool`, the CLI's own name and its JSON input, then its result in an
//! `echo`): a call counts once its result is logged; one still without its result is said to be
//! running, never counted as done. No number is guessed: a file counts once however often it
//! is read, and a call this module does not know counts as another tool.

use std::collections::VecDeque;
use std::sync::OnceLock;

use serde_json::Value;

pub mod said;
pub mod unfold;

/// What one call does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Reads a file.
    Read(String),
    /// Changes these files (writes, edits, a patch).
    Change(Vec<String>),
    /// Runs a command.
    Command(String),
    /// Searches the files (a pattern, a glob).
    Search(String),
    /// Looks something up on the web (a query, a page).
    Web(String),
    /// Has a1pa make an image (its description, `image_gen`).
    Image(String),
    /// Shows the user images in the chat (`show_image`): the line said under them, and the names
    /// of the files it shows (none when its input is cut short).
    Show { caption: String, files: Vec<String> },
    /// Opens the conversation's memory (`recall`).
    Memory,
    /// Keeps the agent's own task list (Claude Code's `TaskCreate`, `TaskUpdate`, `TodoWrite`):
    /// its card shows it (`todos`), the steps line says it once.
    List,
    /// Hands a task to a subagent.
    Agent(String),
    /// Starts another conversation on a task (its title), or writes to one (the words), or
    /// reads, lists or stops them (`subchats`).
    Chat(Chats, String),
    /// Anything else, by the tool's name.
    Other(String),
}

/// The act of a call as logged: `Name {json}`.
pub fn act(call: &str) -> Act {
    let (name, raw) = match call.find(|c: char| c.is_whitespace() || c == '{') {
        Some(at) => (&call[..at], call[at..].trim_start()),
        None => (call, ""),
    };
    let json: Option<Value> = serde_json::from_str(raw).ok();
    // The field a call names its target by; owned, the act outlives the logged text. A call
    // cut into pages has only its head here: its target, which comes first, is read from the
    // text itself. A call without it names nothing (an empty target is said as such).
    let field = |k: &str| match &json {
        Some(v) => v[k].as_str().unwrap_or_default().to_string(),
        None => head_field(raw, k).unwrap_or_default(),
    };
    // An agent of the Agent Client Protocol logs a call under its kind (`acp::update`): one of
    // a1pa's image tools is read by the name its input carries.
    let name = json.as_ref().and_then(image_tool_named).unwrap_or(name);
    match name {
        "Read" => Act::Read(field("file_path")),
        "Write" | "Edit" | "MultiEdit" => Act::Change(vec![field("file_path")]),
        "NotebookEdit" => Act::Change(vec![field("notebook_path")]),
        "Bash" | "PowerShell" | "commandExecution" | crate::longrun::prompt::RUN => {
            Act::Command(field("command"))
        }
        crate::python::NAME => {
            // A cell can call functions with arbitrary full-access effects. Treat execution as
            // a command for the existing review preference; never pretend it only read files.
            let mut code = field("code");
            code.insert_str(0, "Python cell:\n");
            Act::Command(code)
        }
        "Grep" | "Glob" => Act::Search(field("pattern")),
        "WebSearch" | "webSearch" => Act::Web(field("query")),
        // The provider's own: a search names its query, a page it opened its address.
        "web_search" => Act::Web(
            Some(field("query"))
                .filter(|q| !q.is_empty())
                .unwrap_or_else(|| field("url")),
        ),
        "WebFetch" => Act::Web(field("url")),
        crate::image_gen::TOOL => Act::Image(field("prompt")),
        crate::show_image::TOOL => Act::Show {
            caption: field("caption"),
            files: json
                .as_ref()
                .map(crate::show_image::files)
                .unwrap_or_default(),
        },
        "Task" | "Agent" => Act::Agent(field("description")),
        "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "TodoWrite" => Act::List,
        // Each file of the patch, as Codex lists them; a patch cut into pages names its files
        // in its head, each a `"path"` before its diff.
        "fileChange" => Act::Change(match &json {
            Some(v) => v["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["path"].as_str())
                .map(str::to_string)
                .collect(),
            None => head_fields(raw, "path"),
        }),
        // What an agent of the Agent Client Protocol's call does, by the protocol's own word
        // for it (`acp::update`): its target in its input, else in the files it names.
        // Its command as a line, or as words (joined as a shell line would show them).
        "execute" => Act::Command(match json.as_ref().map(|v| &v["command"]) {
            Some(Value::Array(words)) => {
                // Borrowed words, joined once into the line shown.
                let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
                words.join(" ")
            }
            _ => field("command"),
        }),
        "read" => Act::Read(paths(&json).into_iter().next().unwrap_or_default()),
        "edit" | "delete" | "move" => Act::Change(paths(&json)),
        "search" => Act::Search(field("pattern")),
        "fetch" => Act::Web(field("url")),
        crate::subchats::prompt::START => Act::Chat(Chats::Start, field("title")),
        crate::subchats::prompt::MESSAGE => Act::Chat(Chats::Write, field("text")),
        crate::rooms::prompt::POST => Act::Chat(Chats::Post, field("text")),
        crate::rooms::prompt::READ | crate::rooms::prompt::MEMBERS => {
            Act::Chat(Chats::Look, name.to_string())
        }
        crate::subchats::prompt::READ
        | crate::subchats::prompt::LIST
        | crate::subchats::prompt::STOP
        | crate::subchats::prompt::MODELS => Act::Chat(Chats::Look, name.to_string()),
        _ if is_memory_tool(name) => Act::Memory,
        // The name is kept to say which tool it was.
        _ => Act::Other(name.to_string()),
    }
}

/// The image tool of a1pa's (`generate_image`, `show_image`) a call's input names in its `tool`
/// field (`other {"tool":"mcp__a1pa__show_image",…}`), past a server's prefix; None for any
/// other: the steps read those images by the name the call was made by.
fn image_tool_named(input: &Value) -> Option<&'static str> {
    let named = input["tool"].as_str()?;
    let bare = named
        .rsplit(['/', ':', '.'])
        .next()?
        .rsplit("__")
        .next()?
        .trim();
    [crate::image_gen::TOOL, crate::show_image::TOOL]
        .into_iter()
        .find(|tool| *tool == bare)
}

/// What a call does with other conversations. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chats {
    /// Starts one.
    Start,
    /// Writes to one.
    Write,
    /// Posts in its room (`rooms`).
    Post,
    /// Reads, lists or stops them, or lists the models they can run on.
    Look,
}

/// The files an agent's call names: its `path`, else its `paths` (owned: the act outlives the
/// logged text).
fn paths(json: &Option<Value>) -> Vec<String> {
    let Some(v) = json else {
        return Vec::new();
    };
    match v["path"].as_str() {
        Some(p) => vec![p.to_string()],
        None => v["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect(),
    }
}

/// The string field `key` of a JSON object cut short: what follows `"key":"`, up to its
/// closing quote, unescaped. None: not there, or cut before its end.
fn head_field(text: &str, key: &str) -> Option<String> {
    // The quoted key, to find it (a short string, once per cut call).
    let quoted = format!("\"{key}\"");
    let after = &text[text.find(&quoted)? + quoted.len()..];
    let after = after
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    let mut escaped = false;
    for (at, c) in after.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => {
                // As a JSON string, to undo its escapes (`\\` in a Windows path).
                return serde_json::from_str(&format!("\"{}\"", &after[..at])).ok();
            }
            _ => escaped = false,
        }
    }
    None
}

/// Every whole string field `key` of a JSON text cut short, in order.
fn head_fields(text: &str, key: &str) -> Vec<String> {
    // The quoted key, to find each one (a short string, once per cut call).
    let quoted = format!("\"{key}\"");
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(&quoted) {
        // From this key on: the first field found there is this one.
        if let Some(value) = head_field(&rest[at..], key) {
            found.push(value);
        }
        rest = &rest[at + quoted.len()..];
    }
    found
}

/// Whether a turn is at work: the calls without a result of its steps run (else they were cut
/// short). The same rule for every interface.
pub fn live(turn: Option<&crate::TurnState>) -> bool {
    matches!(turn, Some(crate::TurnState::Running))
}

/// Whether the steps starting at message `first` belong to the turn at work, opened by message
/// `opener` (`waiting::at_work`; None: not known, the turn is all there is): their calls without
/// a result run, even when the agent wrote after them (a command it waits on in the
/// background). Steps from before the turn that never got their result were cut short. The same
/// rule for every interface.
pub fn steps_live(turn: Option<&crate::TurnState>, opener: Option<u64>, first: u64) -> bool {
    live(turn) && opener.is_none_or(|o| first >= o)
}

/// Whether `name` is one of the memory's own tools, as the model calls them.
pub fn is_memory_tool(name: &str) -> bool {
    // Their names, listed once: the tools never change while the app runs.
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES
        .get_or_init(|| crate::tools::specs().into_iter().map(|s| s.name).collect())
        .iter()
        .any(|n| n == name)
}

/// What the calls of a turn did so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// The files read and changed, each once: the counts say files, not calls. Kept while the
    /// turn's calls come in, to know a file already counted.
    read: Vec<String>,
    changed: Vec<String>,
    pub commands: usize,
    pub searches: usize,
    pub web: usize,
    /// Images made (`image_gen`), and their ids in the files' store: the chat shows them.
    pub images: usize,
    pub made: Vec<crate::image_gen::Image>,
    /// Images asked for and not made (their result names none: an `error:`).
    pub unmade: usize,
    /// The images shown to the user (`show_image`), call by call with their lines: the chat
    /// shows them. And those named that could not be shown.
    pub shown: Vec<crate::show_image::Shown>,
    pub unshown: usize,
    pub memory: usize,
    pub agents: usize,
    /// Conversations started, and messages written to others (`subchats`).
    pub started: usize,
    pub wrote: usize,
    /// Posts in the conversation's room (`rooms`).
    pub posted: usize,
    pub other: usize,
    /// Calls that kept the agent's task list.
    pub lists: usize,
    /// Changes refused or failed (their result an `error:`): they changed no file.
    pub refused: usize,
    /// Commands the user declined: they never ran.
    pub not_run: usize,
    /// The calls whose result has not come yet, the oldest first (a CLI may call several at
    /// once, and their results come in that order).
    pending: VecDeque<Act>,
    /// Classification at admission, independent of completion counts: a frame need not parse
    /// the journal or walk pending calls to keep memory groups folded while they run.
    memory_calls: Option<bool>,
}

impl Activity {
    /// A call logged (its `tool` message): running until its result comes.
    pub fn call(&mut self, text: &str) {
        let action = act(text);
        self.memory_calls = Some(self.memory_calls != Some(false) && matches!(action, Act::Memory));
        self.pending.push_back(action);
    }

    /// A result logged (an `echo`, its first page): the oldest call running is done. A change
    /// refused or failed (`error:`) changed no file.
    pub fn result(&mut self, text: &str) {
        let Some(done) = self.pending.pop_front() else {
            return;
        };
        if matches!(done, Act::Change(_)) && !crate::changes::went_through(text) {
            self.refused += 1;
            return;
        }
        // A command the user declined (by its button, or by a message) never ran.
        if matches!(done, Act::Command(_))
            && (crate::changes::declined(text) || crate::changes::answered(text))
        {
            self.not_run += 1;
            return;
        }
        let note = |set: &mut Vec<String>, path: String| {
            if !set.contains(&path) {
                set.push(path);
            }
        };
        match done {
            Act::Read(path) => note(&mut self.read, path),
            Act::Change(paths) => paths.into_iter().for_each(|p| note(&mut self.changed, p)),
            Act::Command(_) => self.commands += 1,
            Act::Search(_) => self.searches += 1,
            Act::Web(_) => self.web += 1,
            Act::Image(_) => {
                let made = crate::image_gen::kept_in(text);
                if made.is_empty() {
                    self.unmade += 1;
                } else {
                    self.images += 1;
                    self.made.extend(made);
                }
            }
            Act::Show { caption, files } => {
                let images = crate::image_gen::kept_in(text);
                // A call whose input was cut short still counts one image not shown.
                let floor = usize::from(images.is_empty());
                self.unshown += files.len().saturating_sub(images.len()).max(floor);
                if !images.is_empty() {
                    // The agent's words, shown in the interfaces' own lines: in plain words
                    // (AGENTS.md section 4), once. Shared: every frame that draws it takes it as
                    // it is.
                    let caption = std::sync::Arc::from(crate::words::plain(caption.trim()));
                    self.shown
                        .push(crate::show_image::Shown { caption, images });
                }
            }
            Act::Memory => self.memory += 1,
            Act::List => self.lists += 1,
            Act::Agent(_) => self.agents += 1,
            Act::Chat(Chats::Start, _) => self.started += 1,
            Act::Chat(Chats::Write, _) => self.wrote += 1,
            Act::Chat(Chats::Post, _) => self.posted += 1,
            Act::Chat(Chats::Look, _) | Act::Other(_) => self.other += 1,
        }
    }

    pub fn files_read(&self) -> usize {
        self.read.len()
    }

    pub fn files_changed(&self) -> usize {
        self.changed.len()
    }

    /// The images shown to the user, every call's.
    pub fn shown_images(&self) -> usize {
        self.shown.iter().map(|s| s.images.len()).sum()
    }

    /// The calls still waiting for their result.
    pub fn running(&self) -> usize {
        self.pending.len()
    }

    /// At least one call, all memory lookups, including those still awaiting a result.
    /// Unlike `only_memory`, this classifies the group without claiming any call finished.
    pub fn memory_calls_only(&self) -> bool {
        self.memory_calls == Some(true)
    }

    /// Whether every call opened the memory, and nothing else: the memory's own quiet line.
    pub fn only_memory(&self) -> bool {
        self.memory > 0
            && self.running() == 0
            && self.files_read() + self.files_changed() == 0
            && self.commands
                + self.searches
                + self.web
                + self.images
                + self.unmade
                + self.shown_images()
                + self.unshown
                + self.agents
                + self.started
                + self.wrote
                + self.posted
                + self.other
                + self.lists
                + self.refused
                + self.not_run
                == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps of the turn at work run while it works, whatever came after them; those from
    /// before it, and any once it rests, do not.
    #[test]
    fn the_turn_at_works_steps_run_and_no_others() {
        let running = Some(&crate::TurnState::Running);
        assert!(steps_live(running, Some(10), 12));
        assert!(
            !steps_live(running, Some(10), 3),
            "before the turn: cut short"
        );
        assert!(!steps_live(Some(&crate::TurnState::Idle), Some(10), 12));
        assert!(steps_live(running, None, 3), "the turn is all there is");
    }

    fn turn(calls: &[(&str, bool)]) -> Activity {
        let mut a = Activity::default();
        for (call, done) in calls {
            a.call(call);
            if *done {
                a.result("ok");
            }
        }
        a
    }

    #[test]
    fn a_coding_turn_says_files_and_commands_never_more_than_done() {
        let a = turn(&[
            (r#"Read {"file_path":"src/a.rs"}"#, true),
            (r#"Read {"file_path":"src/b.rs"}"#, true),
            (r#"Read {"file_path":"src/a.rs"}"#, true),
            (
                r#"Edit {"file_path":"src/a.rs","old_string":"x","new_string":"y"}"#,
                true,
            ),
            (
                r#"fileChange {"changes":[{"path":"src/a.rs"},{"path":"src/c.rs"}]}"#,
                true,
            ),
            (r#"Bash {"command":"cargo test"}"#, true),
            (
                r#"commandExecution {"command":"git status","cwd":"."}"#,
                true,
            ),
            (r#"Grep {"pattern":"fn main"}"#, true),
            (r#"recall {"id":3}"#, true),
            (r#"mcp__docs__lookup {"q":"x"}"#, true),
            (r#"TaskCreate {"subject":"Fix it"}"#, true),
            (r#"TaskUpdate {"taskId":"1","status":"completed"}"#, true),
            (r#"Bash {"command":"cargo build"}"#, false),
        ]);
        assert_eq!(
            (a.files_read(), a.files_changed()),
            (2, 2),
            "files, each once"
        );
        assert_eq!(a.commands, 2, "the command still running is not done");
        assert_eq!((a.searches, a.memory, a.other), (1, 1, 1));
        assert_eq!(a.lists, 2, "the task list kept, never another tool");
        assert_eq!(a.running(), 1);
        assert!(!a.only_memory());
    }

    /// An agent of the Agent Client Protocol logs its calls by the protocol's words for them.
    #[test]
    fn an_agents_calls_are_read_by_their_kind() {
        let a = turn(&[
            (r#"read {"title":"Read a.rs","paths":["/d/a.rs"]}"#, true),
            (r#"read {"path":"/d/a.rs"}"#, true),
            (
                r#"edit {"title":"Write","paths":["/d/a.rs","/d/b.rs"]}"#,
                true,
            ),
            (r#"execute {"title":"Tests","command":"cargo test"}"#, true),
            (r#"search {"pattern":"fn main"}"#, true),
            (r#"fetch {"url":"https://example.com"}"#, true),
            (r#"think {"title":"Plan"}"#, true),
        ]);
        assert_eq!((a.files_read(), a.files_changed()), (1, 2));
        assert_eq!((a.commands, a.searches, a.other), (1, 1, 1));
        // A command given as words reads as its line.
        assert_eq!(
            act(r#"execute {"command":["cargo","test"]}"#),
            Act::Command("cargo test".into())
        );
    }

    #[test]
    fn results_close_calls_made_together_in_order() {
        let mut a = Activity::default();
        a.call(r#"Read {"file_path":"a"}"#);
        a.call(r#"Bash {"command":"ls"}"#);
        a.result("ok");
        assert_eq!((a.files_read(), a.commands, a.running()), (1, 0, 1));
        a.result("ok");
        a.result("ok");
        assert_eq!(
            (a.commands, a.running()),
            (1, 0),
            "a stray result changes nothing"
        );
    }

    /// The line and the diff agree: a refused edit changed nothing, and a patch cut into pages
    /// still names its files.
    #[test]
    fn a_refused_change_changes_nothing_and_a_cut_patch_names_its_files() {
        let mut a = Activity::default();
        a.call(r#"Edit {"file_path":"a.rs","old_string":"x","new_string":"y"}"#);
        a.result("error: User declined tool execution.");
        assert_eq!(a.files_changed(), 0);
        // A command declined by a message never ran: never counted as one that did.
        a.call(r#"Bash {"command":"git tag v1"}"#);
        a.result(&format!("error: {}", alpaa_core::ANSWERED));
        assert_eq!((a.commands, a.not_run), (0, 1));
        // An image that could not be made is never counted as one made.
        a.call(r#"generate_image {"prompt":"a logo"}"#);
        a.result("error: no image model is available right now (k: down).");
        assert_eq!((a.images, a.unmade, a.made.len()), (0, 1, 0));
        let cut = r#"fileChange {"changes":[{"path":"a.rs","kind":{"type":"update"},"diff":"@@ x"},{"path":"b.rs","kind":{"type":"add"},"diff":"long"#;
        assert_eq!(act(cut), Act::Change(vec!["a.rs".into(), "b.rs".into()]));
    }

    #[test]
    fn a_call_cut_into_pages_still_says_its_file() {
        let head = r#"Write {"file_path":"C:\\work\\big.rs","content":"fn main() { let"#;
        assert_eq!(act(head), Act::Change(vec![r"C:\work\big.rs".to_string()]));
    }

    #[test]
    fn the_memory_alone_keeps_its_own_line() {
        let mut a = Activity::default();
        assert!(!a.memory_calls_only(), "no calls yet");
        a.call(r#"recall {"id":1}"#);
        assert!(
            a.memory_calls_only(),
            "a running recall is already a memory lookup"
        );
        assert!(
            !a.only_memory(),
            "the summary still counts only finished calls"
        );
        assert_eq!(a.memory, 0);
        a.result("ok");
        a.call("recall {}");
        assert!(
            a.memory_calls_only(),
            "another pending lookup keeps the group folded"
        );
        assert_eq!(a.memory, 1);
        a.result("ok");
        assert!(a.only_memory());
        assert_eq!(a.memory, 2);
        a.call(r#"Bash {"command":"echo next"}"#);
        assert!(
            !a.memory_calls_only(),
            "an ordinary tool opens a mixed group"
        );
        a.result("ok");
        assert!(
            !a.memory_calls_only(),
            "completion never changes the classification"
        );
    }
}
