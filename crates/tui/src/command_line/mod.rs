//! a1pa from a shell (`alpaa_engine::command_line`): a front end of the data folder with no
//! screen (`Front::client`), that hears the engine's events (the turns, their failures, the
//! approvals they wait on), asks what it needs, prints the answer and ends. Without an engine that
//! runs, it starts one first (`command_line::hosted`), then speaks to it as to any other. A
//! turn's failure is said in the terminal's own words (`texts`).
//!
//! `ls` and `logs` never start one: with no engine to ask, they read the data folder as it is
//! (`command_line::offline`). `--help` says all of it.
//!
//! From an agent's shell (`A1PA_CONVERSATION`, a conversation of the engine reached), what it
//! does is its conversation's: a `run` is a child of it, a `send` its words to another
//! conversation, a `stop` its stop of another one, each answered in English, the words the agent
//! reads, as the tools that do the same answer them. It never starts a host there.

/// A line on the error output; one closed by its reader (`2>&1 | head -1`) ends nothing.
macro_rules! tell {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr().lock(), $($t)*);
    }};
}

mod list;
mod moving;
mod names;
mod reads;
mod wait;
mod watch;

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use alpaa_engine::command_line::args::{Asked, Line, Wait};
use alpaa_engine::command_line::{CONVERSATION, said};
use alpaa_engine::host::{Front, LinkState};
use serde_json::{Value, json};

use names::known;
use reads::{export_all, help, offline, print_logs};
use wait::Since;
use watch::{Watch, linked};

/// How long the engine that runs is waited for before one is started for the command; then how
/// long that one is waited for (it opens the folder first), and one that takes the place of a
/// host that left. From an agent's shell, where no host is started, a little longer than the
/// first wait (a busy engine).
const FIRST_LINK: Duration = Duration::from_millis(1500);
const HOST_LINK: Duration = Duration::from_secs(30);
const AGENT_LINK: Duration = Duration::from_secs(5);
/// How long what streamed at the link is waited for (the turns at work, their failures).
const CATCH_UP: Duration = Duration::from_secs(5);

/// Runs the command line `args` (its command first): what the process returns (0: done, 1: it
/// could not be, 2: a line not taken).
pub fn main(args: Vec<String>) -> i32 {
    // As the terminal: `A1PA_DATA` if set; a demo without it acts on a throwaway folder, never
    // on the user's own data.
    let demo = std::env::var_os("A1PA_SCENARIO").is_some_and(|s| !s.is_empty());
    let paths = match std::env::var_os("A1PA_DATA").is_some_and(|d| !d.is_empty()) || !demo {
        true => alpaa_engine::config::Paths::detect(),
        false => {
            let dir = std::env::temp_dir().join(format!("a1pa-cli-{}", std::process::id()));
            alpaa_engine::config::Paths::in_dir(&dir)
        }
    };
    // An agent's conversation, when its shell typed the command.
    let caller = std::env::var(CONVERSATION)
        .ok()
        .filter(|c| !c.trim().is_empty());
    // The words: an agent's in English, as its tools answer; a person's in the interface's
    // language, read from the settings file (the engine is not reached yet).
    let lang = match (
        &caller,
        std::env::var("A1PA_LANG").ok().filter(|t| !t.is_empty()),
    ) {
        (Some(_), _) => alpaa_engine::lang::Lang::En,
        (None, Some(tag)) => alpaa_engine::lang::from_tag(&tag),
        (None, None) => {
            alpaa_engine::lang::resolve(alpaa_engine::config::Config::peek(&paths.config).language)
        }
    };
    alpaa_engine::lang::set(lang);
    let line = match alpaa_engine::command_line::args::read(args) {
        Ok(line) => line,
        Err(said) => {
            tell!("{said}");
            return 2;
        }
    };
    if line.asked == Asked::Help {
        say(&help());
        return 0;
    }
    if let Asked::ExportAll { folder, which } = &line.asked {
        return export_all(&paths, folder, which, line.json);
    }
    let data = &paths.data;
    match line.asked {
        Asked::HandOver { how, open, back } => {
            return moving::hand_over(data, how, (open, back), line.json);
        }
        Asked::TakeBack { went_on, alone } => {
            return moving::take_back(data, went_on, alone, line.json);
        }
        _ => {}
    }
    // `ls` and `logs` with no engine on the folder: read as it is, nothing started or written
    // (not even a log line).
    let reads = matches!(line.asked, Asked::List | Asked::Logs { .. } | Asked::Debug);
    if reads && !alpaa_engine::host::held(data) {
        return offline(&paths, line);
    }
    // Another app has a1pa's work: nothing is asked here, and no host is started for it.
    if alpaa_engine::moving::moved(data).is_some() {
        tell!("{}", said::moved());
        return 1;
    }
    // Warnings to the data folder, the rest in memory: the output is the command's answer.
    alpaa_engine::logs::install(data, false);
    // Shared with the front end's sink, which tells it what the engine says.
    let watch = Arc::new(Watch::default());
    let heard = Arc::clone(&watch);
    let front = Front::client(data, move |ev| heard.hear(ev));
    if !reach(&watch, data, caller.is_some(), reads) {
        front.quit();
        // Another build holds the folder, or its engine does not answer: read as it is.
        return match reads {
            true => offline(&paths, line),
            false => 1,
        };
    }
    // What streamed at that moment: the turns at work, the failures shown (before the command:
    // a `wait` on a conversation at rest says its own, the others are not the command's).
    watch.until(CATCH_UP, |h| {
        matches!(h.link, Some(LinkState::CaughtUp { .. }))
    });
    {
        let mut h = watch.heard();
        h.shown = std::mem::take(&mut h.failures);
    }
    // An agent's conversation the engine reached does not know (its shell set another data
    // folder): the command is a person's there.
    let caller = caller.filter(|c| known(&front, c).is_some());
    let code = run(&front, &watch, line, caller.as_deref());
    // What no host took yet is kept on disk for the next one (`outbox`).
    front.quit();
    code
}

/// Reaches the engine that runs, or a host started for the command (never from an agent's
/// shell: its sandbox may keep it from the engine that launched it, and a second engine could
/// take the folder; never for a command that only `reads`, which then reads the folder as it
/// is). Whether it did; what went wrong is said, but for a read.
fn reach(watch: &Watch, data: &std::path::Path, agent: bool, reads: bool) -> bool {
    let other = |w: &Watch| matches!(w.heard().link, Some(LinkState::OtherBuild { .. }));
    if watch.until(FIRST_LINK, |h| linked(&h.link)) {
        return true;
    }
    if reads {
        return false;
    }
    let reached = match agent {
        true => watch.until(AGENT_LINK, |h| linked(&h.link)),
        false => {
            let started = !other(watch) && alpaa_engine::command_line::hosted::start(data);
            started && watch.until(HOST_LINK, |h| linked(&h.link))
        }
    };
    if reached {
        return true;
    }
    // Copied: the version's words outlive the lock.
    let theirs = match &watch.heard().link {
        Some(LinkState::OtherBuild { theirs }) => Some(theirs.clone()),
        _ => None,
    };
    match (theirs, agent) {
        // Allocated: the line said, once.
        (Some(theirs), _) => tell!("{}", said::other_build().replace("{arg}", &theirs)),
        (None, true) => tell!("{}", said::agent_not_reached()),
        (None, false) => tell!("{}", said::not_reached()),
    }
    false
}

/// What the command does, once an engine is reached.
fn run(front: &Front, watch: &Watch, line: Line, caller: Option<&str>) -> i32 {
    let json = line.json;
    match line.asked {
        // Said before any engine is asked.
        Asked::Help | Asked::ExportAll { .. } | Asked::HandOver { .. } | Asked::TakeBack { .. } => {
            0
        }
        Asked::List => list::list(front, watch, json),
        Asked::Debug => match front.debug_state() {
            Some(state) => {
                // Allocated once for output: compact JSON for scripts, indented for a person.
                let result = if json {
                    serde_json::to_string(&state)
                } else {
                    serde_json::to_string_pretty(&state)
                };
                match result {
                    Ok(text) => {
                        say(&text);
                        0
                    }
                    Err(_) => {
                        tell!("{}", said::no_answer());
                        1
                    }
                }
            }
            None => {
                tell!("{}", said::no_answer());
                1
            }
        },
        Asked::Stop { id } => stop(front, &id, caller),
        Asked::Logs { id, tail } => logs(front, id, tail, json),
        Asked::WaitFor { id } => {
            if known(front, &id).is_none() {
                return missing(&id);
            }
            if caller.is_some_and(|c| names::above(front, c, &id)) {
                tell!("{}", said::waits_on_itself());
                return 1;
            }
            let since = Since {
                after: 0,
                shown: true,
                sent: false,
                opens: false,
                may_host: caller.is_none(),
            };
            wait::finish(front, watch, &id, since, json)
        }
        Asked::Run {
            text,
            model,
            folders,
            preset,
            wait,
        } => {
            let pick = match model {
                Some((connector, model)) => match names::picked(front, &connector, &model) {
                    Ok(p) => Some(p),
                    Err(said) => {
                        tell!("{said}");
                        return 1;
                    }
                },
                None => None,
            };
            let folders = names::folders(folders);
            let id = match caller {
                // From an agent's shell: its child, in its folders unless told; the preset read
                // by the host, as the agent's tools read it.
                Some(parent) => {
                    // Owned: the command travels to the host.
                    let asked =
                        front.cli_child_read(parent.to_string(), text, folders, pick, preset);
                    match asked {
                        Some(Ok(started)) => {
                            if !waits(wait, caller) {
                                // The agent reads that its report comes back to it.
                                tell!("{}", started.said);
                            }
                            started.id
                        }
                        Some(Err(why)) => {
                            tell!("{why}");
                            return 1;
                        }
                        None => {
                            tell!("{}", said::no_answer());
                            return 1;
                        }
                    }
                }
                None => match person_run(front, text, folders, pick, preset) {
                    Ok(id) => id,
                    Err(code) => return code,
                },
            };
            match waits(wait, caller) {
                false => started(&id, json),
                true => {
                    tell!("{}", said::waits_on().replace("{arg}", &id));
                    let since = Since {
                        after: 0,
                        shown: false,
                        sent: true,
                        opens: caller.is_none(),
                        may_host: caller.is_none(),
                    };
                    wait::finish(front, watch, &id, since, json)
                }
            }
        }
        Asked::Send { id, text, wait } => send(front, watch, id, text, wait, caller, json),
    }
}

/// A person's `run`: a new conversation in its folders (where the command was typed when none
/// is given), as the ready-made agent or the preset named and on the model named (a model named
/// wins: a preset's effort and speed kept on its connector where that model takes them, an
/// agent's not, as `start_chat` takes it), and its message. What it runs on is that
/// conversation's alone, never the model of new conversations. Its id; Err: what the process
/// returns, said.
fn person_run(
    front: &Front,
    text: String,
    folders: Vec<std::path::PathBuf>,
    pick: Option<alpaa_core::Pick>,
    preset: Option<String>,
) -> Result<String, i32> {
    let named = match preset.map(|name| names::named(front, &name)) {
        Some(Err(said)) => {
            tell!("{said}");
            return Err(1);
        }
        Some(Ok(n)) => Some(n),
        None => None,
    };
    let folders = match folders.is_empty() {
        // Where the command was typed: a project's folder, as a CLI works.
        // Allocated: the one folder, for the host.
        true => std::env::current_dir().into_iter().collect(),
        false => folders,
    };
    let Some(m) = front.create_in(folders) else {
        tell!("{}", said::not_started());
        return Err(1);
    };
    // Set by the host on the new conversation alone, the line's model with it.
    match named {
        // Resolved by the host on the conversation's own pick; a model named on the line wins,
        // with its own effort, as `start_chat` takes one beside an agent.
        Some(names::Named::Agent(agent)) => {
            // Owned: the command travels to the host.
            front.apply_agent(m.id.clone(), agent.name().to_string(), pick);
        }
        // Owned: the command travels to the host, the preset's name with it.
        Some(names::Named::Preset(name)) => front.cli_pick(m.id.clone(), Some(name), pick),
        None if pick.is_some() => front.cli_pick(m.id.clone(), None, pick),
        None => {}
    }
    // Owned: the command travels to the host.
    match front.cli_send_read(m.id.clone(), text) {
        Some(Some(_)) => Ok(m.id),
        Some(None) => {
            tell!("{}", said::not_started());
            Err(1)
        }
        None => {
            tell!("{}", said::no_answer());
            Err(1)
        }
    }
}

/// `send`: a person's message, or an agent's words to another conversation; then its reply, or
/// its id at once. A room takes the words and starts no turn: the command does not wait there.
fn send(
    front: &Front,
    watch: &Watch,
    id: String,
    text: String,
    wait: Wait,
    caller: Option<&str>,
    json: bool,
) -> i32 {
    let Some(meta) = known(front, &id) else {
        return missing(&id);
    };
    let waits = waits(wait, caller) && meta.room.is_none();
    if waits && caller.is_some_and(|c| names::above(front, c, &id)) {
        tell!("{}", said::waits_on_itself());
        return 1;
    }
    let before = match caller {
        Some(from) => {
            // Read first: where the reply to its words starts (never made up when unread).
            // Owned: the id travels to the host.
            let before = match front.cli_reply_read(id.clone(), None) {
                Some(Some(r)) => r.count,
                Some(None) => return missing(&id),
                None => {
                    tell!("{}", said::no_answer());
                    return 1;
                }
            };
            // Owned: the command travels to the host.
            match front.cli_mail_read(from.to_string(), id.clone(), text) {
                Some(Ok(said)) => {
                    if !waits {
                        // The agent reads what comes back to it.
                        tell!("{said}");
                    }
                }
                Some(Err(why)) => {
                    tell!("{why}");
                    return 1;
                }
                None => {
                    tell!("{}", said::no_answer());
                    return 1;
                }
            }
            before
        }
        // The count it held when the message went, from the host itself.
        // Owned: the command travels to the host.
        None => match front.cli_send_read(id.clone(), text) {
            Some(Some(count)) => count,
            Some(None) => return missing(&id),
            None => {
                tell!("{}", said::no_answer());
                return 1;
            }
        },
    };
    if meta.room.is_some() {
        // Allocated: the line said, once.
        tell!("{}", said::room_no_turn().replace("{arg}", &id));
        return started(&id, json);
    }
    match waits {
        false => started(&id, json),
        true => {
            let since = Since {
                after: before,
                shown: false,
                sent: true,
                opens: caller.is_none(),
                may_host: caller.is_none(),
            };
            wait::finish(front, watch, &id, since, json)
        }
    }
}

/// `stop`: an agent's stops another conversation, as `stop_chat` does, and says what it did; a
/// person's is the user's own Stop.
fn stop(front: &Front, id: &str, caller: Option<&str>) -> i32 {
    if known(front, id).is_none() {
        return missing(id);
    }
    // Owned: the command travels to the host.
    match front.cli_stop_read(id.to_string(), caller.map(str::to_string)) {
        Some(Ok(said)) => {
            if !said.is_empty() {
                say(&said);
            }
            0
        }
        Some(Err(why)) => {
            tell!("{why}");
            1
        }
        None => {
            tell!("{}", said::no_answer());
            1
        }
    }
}

/// `logs`: the last messages, one each (`id|kind: text`), or as a list in JSON.
fn logs(front: &Front, id: String, tail: u64, json: bool) -> i32 {
    // Copied: the id travels to the host, and is said back with the messages.
    let read = match front.cli_tail_read(id.clone(), tail) {
        Some(Some(read)) => read,
        Some(None) => return missing(&id),
        None => {
            tell!("{}", said::no_answer());
            return 1;
        }
    };
    print_logs(&id, &read, json)
}

/// Whether the command waits for its turn: a person's waits, an agent's does not (its child's
/// report reaches it as a message), unless told.
pub(super) fn waits(wait: Wait, caller: Option<&str>) -> bool {
    match wait {
        Wait::Yes => true,
        Wait::No => false,
        Wait::Default => caller.is_none(),
    }
}

fn missing(id: &str) -> i32 {
    // Allocated: the line said, once.
    tell!("{}", said::no_conversation().replace("{arg}", id));
    1
}

/// The answer of a command that does not wait: the conversation's id.
fn started(id: &str, json: bool) -> i32 {
    match json {
        true => out(&json!({ "id": id })),
        false => say(id),
    }
    0
}

/// A line on the standard output; a pipe closed by its reader (`| head -1`) ends nothing.
fn say(text: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{text}");
}

/// A value written on the output, a line.
fn out(v: &Value) {
    let _ = writeln!(std::io::stdout().lock(), "{v}");
}
