//! The command line's words: which command, on what, and how it answers. A command this version
//! does not know, or one missing what it needs, says so with the usage (`said::usage`).

use std::path::PathBuf;

use crate::export::all::Which;

/// What a command line asks.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// A new conversation with this message (a child of the agent's conversation, from an
    /// agent's shell).
    Run {
        text: String,
        /// `connector/model`, as the model picker names them.
        model: Option<(String, String)>,
        folders: Vec<PathBuf>,
        preset: Option<String>,
        wait: Wait,
    },
    Send {
        id: String,
        text: String,
        wait: Wait,
    },
    List,
    /// Numeric live state only, without starting a host.
    Debug,
    /// The conversation's turn waited for, its last reply said.
    WaitFor {
        id: String,
    },
    /// Its last messages (`tail`, 20 when not given).
    Logs {
        id: String,
        tail: u64,
    },
    Stop {
        id: String,
    },
    /// Everything written out to a folder (`export::all`), read from the data folder as it is.
    ExportAll {
        folder: PathBuf,
        which: Which,
    },
    /// Another app takes a1pa's work (`moving`).
    HandOver {
        how: HandOver,
        /// The program and its arguments that show the other app.
        open: Vec<String>,
        /// Those that have it give the work back.
        back: Vec<String>,
    },
    /// a1pa takes it back; the file names what went on in the other app.
    TakeBack {
        went_on: Option<PathBuf>,
        /// Not asked of the other app, which cannot start: what it did is not known.
        alone: bool,
    },
    /// How to use it all (`help`, `--help`, `-h`, also after a command).
    Help,
}

/// How another app takes a1pa's work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HandOver {
    /// Once nothing works any more, nothing new beginning meanwhile.
    #[default]
    AtRest,
    /// At once: what works stops.
    Now,
    /// Not after all.
    Cancel,
    /// Not yet: what works is said.
    Look,
}

/// Whether a command waits for the turn it starts to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// As its caller does by default: a person waits, an agent does not (its child's report
    /// reaches it as a message).
    Default,
    Yes,
    No,
}

/// A command line read: what it asks, and whether it answers in JSON.
#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub asked: Asked,
    pub json: bool,
}

/// Messages a `logs` shows when not told.
pub const TAIL: u64 = 20;

/// Whether `word` reads as a conversation's id (8 hexadecimal digits or more, a mistyped id
/// included: it is then said unknown, never sent as a message elsewhere).
fn is_id(word: &str) -> bool {
    word.len() >= 8 && word.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The command line `args` (its first word the command): what it asks, or what to say for a
/// line this version does not take (the usage follows it).
pub fn read(args: impl IntoIterator<Item = String>) -> Result<Line, String> {
    let mut args = args.into_iter();
    let command = args.next().unwrap_or_default();
    let help = Line {
        asked: Asked::Help,
        json: false,
    };
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        return Ok(help);
    }
    // Allocated: the words after the command, read once.
    let mut words: Vec<String> = Vec::new();
    let (mut model, mut folders, mut preset) = (None, Vec::new(), None);
    let (mut wait, mut json, mut tail) = (Wait::Default, false, None);
    // Allocated: the ids named, one but for an export of a few.
    let mut conversations: Vec<String> = Vec::new();
    let mut header_only = false;
    let (mut how, mut went_on, mut without) = (HandOver::default(), None, false);
    // Allocated: a program and its few arguments, once.
    let (mut open, mut back): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    // The options given, as typed (said back when one does not go with the command), and how
    // many words came before `--` (an id is never read after it).
    // Allocated: the options' names as typed, a few, once.
    let mut given: Vec<(Opt, String)> = Vec::new();
    let mut before_dashes = usize::MAX;
    while let Some(arg) = args.next() {
        // Owned: the option's name and its value outlive `arg`, which `words` may take (a few
        // short strings per command line, read once).
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            // Not an option: words, taken as they are (no copy).
            _ if !arg.starts_with('-') || arg.contains(char::is_whitespace) => {
                words.push(arg);
                continue;
            }
            _ => (arg.clone(), None),
        };
        let opt = match name.as_str() {
            "--help" | "-h" => return Ok(help),
            "--json" => {
                json = true;
                Opt::Json
            }
            "--no-wait" => {
                wait = Wait::No;
                Opt::Wait
            }
            "--wait" => {
                wait = Wait::Yes;
                Opt::Wait
            }
            "--model" | "-m" => {
                let v = value(inline, &mut args, &name)?;
                let Some((c, m)) = v
                    .split_once('/')
                    .filter(|(c, m)| !c.is_empty() && !m.is_empty())
                else {
                    return Err(said(super::said::model_form(), &v));
                };
                // Owned: the line read keeps the connector and the model.
                model = Some((c.to_string(), m.to_string()));
                Opt::New
            }
            "--folder" | "-f" => {
                // Owned: the line read keeps the folder as typed.
                folders.push(PathBuf::from(value(inline, &mut args, &name)?));
                Opt::New
            }
            "--preset" | "-p" => {
                preset = Some(value(inline, &mut args, &name)?);
                Opt::New
            }
            "--conversation" | "-c" => {
                conversations.push(value(inline, &mut args, &name)?);
                Opt::Conversation
            }
            "--header-only" => {
                header_only = true;
                Opt::HeaderOnly
            }
            "--now" => {
                how = HandOver::Now;
                Opt::Move
            }
            "--cancel" => {
                how = HandOver::Cancel;
                Opt::Move
            }
            "--look" => {
                how = HandOver::Look;
                Opt::Move
            }
            "--open" => {
                open.push(value(inline, &mut args, &name)?);
                Opt::Move
            }
            "--back" => {
                back.push(value(inline, &mut args, &name)?);
                Opt::Move
            }
            "--without-paseo" => {
                without = true;
                Opt::Back
            }
            "--went-on" => {
                went_on = Some(PathBuf::from(value(inline, &mut args, &name)?));
                Opt::Back
            }
            "--tail" | "-n" => {
                let v = value(inline, &mut args, &name)?;
                match v.parse::<u64>() {
                    Ok(n) if n > 0 => tail = Some(n),
                    _ => return Err(said(super::said::tail_number(), &v)),
                }
                Opt::Tail
            }
            // `--` ends the options: what follows is words, a leading dash and all.
            "--" => {
                before_dashes = words.len();
                words.extend(args.by_ref());
                continue;
            }
            // A quoted message that starts with a dash (a Markdown list) is words.
            other
                if other.starts_with('-')
                    && other.len() > 1
                    && !other.contains(char::is_whitespace) =>
            {
                return Err(said(super::said::unknown_option(), other));
            }
            _ => {
                words.push(arg);
                continue;
            }
        };
        given.push((opt, name));
    }
    let first = |words: &mut Vec<String>, what: &str| -> Result<String, String> {
        match words.is_empty() {
            true => Err(said(super::said::needs(), what)),
            false => Ok(words.remove(0)),
        }
    };
    // Allocated: the message, its words joined once.
    let rest = |words: Vec<String>| words.join(" ");
    // A command that takes an id alone: a word after it is said, not dropped.
    let alone = |words: &mut Vec<String>| -> Result<String, String> {
        let id = first(words, "id")?;
        match words.first() {
            Some(extra) => Err(said(super::said::extra_words(), extra)),
            None => Ok(id),
        }
    };
    let (asked, takes) = match command.as_str() {
        "run" => {
            let text = rest(words);
            if text.trim().is_empty() {
                return Err(said(super::said::needs(), "message"));
            }
            let asked = Asked::Run {
                text,
                model,
                folders,
                preset,
                wait,
            };
            (asked, &[Opt::Json, Opt::Wait, Opt::New][..])
        }
        // `send <id> "…"`, `send --conversation <id> "…"`, or `send "…"`: a new conversation, as
        // `run` starts one.
        "send" => {
            let id = match conversations.pop() {
                Some(id) => Some(id),
                None if before_dashes > 0 && words.first().is_some_and(|w| is_id(w)) => {
                    Some(words.remove(0))
                }
                None => None,
            };
            let text = rest(words);
            if text.trim().is_empty() {
                return Err(said(super::said::needs(), "message"));
            }
            match id {
                Some(id) => {
                    let asked = Asked::Send { id, text, wait };
                    (asked, &[Opt::Json, Opt::Wait, Opt::Conversation][..])
                }
                None => {
                    let asked = Asked::Run {
                        text,
                        model,
                        folders,
                        preset,
                        wait,
                    };
                    (asked, &[Opt::Json, Opt::Wait, Opt::New][..])
                }
            }
        }
        "ls" => (Asked::List, &[Opt::Json][..]),
        "debug" => {
            if let Some(extra) = words.first() {
                return Err(said(super::said::extra_words(), extra));
            }
            (Asked::Debug, &[Opt::Json][..])
        }
        "wait" => {
            let asked = Asked::WaitFor {
                id: alone(&mut words)?,
            };
            (asked, &[Opt::Json][..])
        }
        "logs" => {
            let asked = Asked::Logs {
                id: alone(&mut words)?,
                tail: tail.unwrap_or(TAIL),
            };
            (asked, &[Opt::Json, Opt::Tail][..])
        }
        "stop" => {
            let asked = Asked::Stop {
                id: alone(&mut words)?,
            };
            (asked, &[][..])
        }
        "hand-over" => {
            if let Some(extra) = words.first() {
                return Err(said(super::said::extra_words(), extra));
            }
            let asked = Asked::HandOver { how, open, back };
            (asked, &[Opt::Json, Opt::Move][..])
        }
        "take-back" => {
            if let Some(extra) = words.first() {
                return Err(said(super::said::extra_words(), extra));
            }
            (
                Asked::TakeBack {
                    went_on,
                    alone: without,
                },
                &[Opt::Json, Opt::Back][..],
            )
        }
        "export-all" => {
            let folder = PathBuf::from(first(&mut words, "folder")?);
            if let Some(extra) = words.first() {
                return Err(said(super::said::extra_words(), extra));
            }
            let which = match (header_only, conversations.is_empty()) {
                (true, _) => Which::None,
                (false, true) => Which::All,
                (false, false) => Which::These(conversations),
            };
            let asked = Asked::ExportAll { folder, which };
            (asked, &[Opt::Json, Opt::Conversation, Opt::HeaderOnly][..])
        }
        other => return Err(said(super::said::unknown_command(), other)),
    };
    if let Some((_, name)) = given.iter().find(|(opt, _)| !takes.contains(opt)) {
        return Err(said(super::said::option_not_here(), name));
    }
    Ok(Line { asked, json })
}

/// What an option is for: which commands take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opt {
    Json,
    Wait,
    /// A new conversation's: its model, its folders, its preset.
    New,
    Conversation,
    Tail,
    /// An export's: no message.
    HeaderOnly,
    /// A move to another app's, and the way back's.
    Move,
    Back,
}

/// An option's value: written after `=`, else the next word; Err: it has none.
fn value(
    inline: Option<String>,
    args: &mut impl Iterator<Item = String>,
    what: &str,
) -> Result<String, String> {
    match inline.or_else(|| args.next()) {
        Some(v) if !v.trim().is_empty() => Ok(v),
        _ => Err(said(super::said::needs_value(), what)),
    }
}

/// What is said for a line not taken (`words`, with `{arg}`), then the usage.
fn said(words: &str, arg: &str) -> String {
    // Allocated: the lines said once, before anything starts.
    format!("{}\n{}", words.replace("{arg}", arg), super::said::usage())
}
