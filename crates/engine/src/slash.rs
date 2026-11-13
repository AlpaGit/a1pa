//! The commands typed at `/` at the start of the field, the same in the terminal, the window and
//! the phone, and in their palettes: one registry. Three kinds share the list that filters while
//! the word is typed (Tab completes it):
//!
//! - a1pa's own commands (`Cmd`), named in French and in English (`/modele` or `/model`, either
//!   way whatever the interface's language): they act in a1pa and are never logged. Without an
//!   argument, a command opens the matching choice;
//! - the prompt templates of the user (`templates`): a Markdown file each, expanded and sent as
//!   the user's message, logged word for word as sent;
//! - the commands the conversation's CLI announces, marked with its name, sent to it as typed.
//!
//! Never blocking: a line that starts with `/` and names nothing known goes as a message, and
//! `//` sends a `/` as written.

pub mod folders;
mod known;
pub mod said;
pub mod templates;

pub use known::{Known, known};

use std::borrow::Cow;

pub use alpaa_connectors::OfferedCommand;
pub use folders::FolderCommands;
pub use templates::Template;

/// One of a1pa's own commands. Copied: a plain value the front ends match on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmd {
    Model,
    Effort,
    Fast,
    Ultrafast,
    Normal,
    Mode,
    Side,
    New,
    Folder,
    Attach,
    Quote,
    Rename,
    Snooze,
    Settle,
    Usage,
    Settings,
    Theme,
    Lang,
    Phone,
    Import,
    Stop,
    Goal,
    /// A wake-up of the conversation (`wake`): `/wake 10m <instruction>`.
    Wake,
    /// A scheduled task (`schedules`): `/schedule every day at 9:00 <instruction>`.
    Schedule,
    /// An issue or a pull request of the folder's forge, joined by its number (`forge`):
    /// `/issue 12`.
    Issue,
    /// A working copy for the conversation (`copies`): `/copy`, `/copy feature`, `/copy #12`.
    Copy,
    Help,
}

/// A command's names, French then English, written without accents (what is typed is read
/// without them too).
struct Names {
    cmd: Cmd,
    fr: &'static str,
    en: &'static str,
}

const ALL: &[Names] = &[
    Names {
        cmd: Cmd::Model,
        fr: "modele",
        en: "model",
    },
    Names {
        cmd: Cmd::Effort,
        fr: "effort",
        en: "effort",
    },
    Names {
        cmd: Cmd::Fast,
        fr: "rapide",
        en: "fast",
    },
    Names {
        cmd: Cmd::Ultrafast,
        fr: "ultrarapide",
        en: "ultrafast",
    },
    Names {
        cmd: Cmd::Normal,
        fr: "normal",
        en: "normal",
    },
    Names {
        cmd: Cmd::Mode,
        fr: "mode",
        en: "mode",
    },
    Names {
        cmd: Cmd::Side,
        fr: "acote",
        en: "side",
    },
    Names {
        cmd: Cmd::New,
        fr: "nouvelle",
        en: "new",
    },
    Names {
        cmd: Cmd::Folder,
        fr: "dossier",
        en: "folder",
    },
    Names {
        cmd: Cmd::Attach,
        fr: "joindre",
        en: "attach",
    },
    Names {
        cmd: Cmd::Quote,
        fr: "citer",
        en: "quote",
    },
    Names {
        cmd: Cmd::Rename,
        fr: "renommer",
        en: "rename",
    },
    Names {
        cmd: Cmd::Snooze,
        fr: "veille",
        en: "snooze",
    },
    Names {
        cmd: Cmd::Settle,
        fr: "ranger",
        en: "settle",
    },
    Names {
        cmd: Cmd::Usage,
        fr: "usage",
        en: "usage",
    },
    Names {
        cmd: Cmd::Settings,
        fr: "reglages",
        en: "settings",
    },
    Names {
        cmd: Cmd::Theme,
        fr: "theme",
        en: "theme",
    },
    Names {
        cmd: Cmd::Lang,
        fr: "langue",
        en: "lang",
    },
    Names {
        cmd: Cmd::Phone,
        fr: "telephone",
        en: "phone",
    },
    Names {
        cmd: Cmd::Import,
        fr: "importer",
        en: "import",
    },
    Names {
        cmd: Cmd::Stop,
        fr: "stop",
        en: "stop",
    },
    Names {
        cmd: Cmd::Goal,
        fr: "objectif",
        en: "goal",
    },
    Names {
        cmd: Cmd::Wake,
        fr: "reveil",
        en: "wake",
    },
    Names {
        cmd: Cmd::Schedule,
        fr: "planifier",
        en: "schedule",
    },
    Names {
        cmd: Cmd::Issue,
        fr: "issue",
        en: "issue",
    },
    Names {
        cmd: Cmd::Copy,
        fr: "copie",
        en: "copy",
    },
    Names {
        cmd: Cmd::Help,
        fr: "aide",
        en: "help",
    },
];

impl Cmd {
    /// Every command, in the order the list shows them.
    pub fn all() -> impl Iterator<Item = Cmd> {
        ALL.iter().map(|n| n.cmd)
    }

    /// Its name in the interface's language, without the `/`.
    pub fn name(self) -> &'static str {
        let n = names(self);
        match crate::lang::current() {
            crate::lang::Lang::Fr => n.fr,
            crate::lang::Lang::En => n.en,
        }
    }

    /// What it does, in the interface's language.
    pub fn about(self) -> &'static str {
        said::about(self)
    }

    /// Whether it takes words after it (`/rename Plan`); one that does opens its choice without.
    pub fn takes_words(self) -> bool {
        !matches!(
            self,
            Cmd::Fast
                | Cmd::Ultrafast
                | Cmd::Normal
                | Cmd::New
                | Cmd::Quote
                | Cmd::Settle
                | Cmd::Usage
                | Cmd::Phone
                | Cmd::Import
                | Cmd::Stop
                | Cmd::Help
        )
    }

    /// The command named `word` (without the `/`), in either language, case and accents aside.
    pub fn named(word: &str) -> Option<Cmd> {
        let word = crate::search::fold(word);
        ALL.iter()
            .find(|n| n.fr == word || n.en == word)
            .map(|n| n.cmd)
    }
}

/// The registry as the phone's page reads it (`phone::web`): each command's names in French and
/// in English, the name of the text that says what it does (`said::WORDS`), whether it takes
/// words, and its name in the code (what the page runs it by).
pub fn for_page() -> serde_json::Value {
    // Allocated: the table, once per page served.
    let all: Vec<serde_json::Value> = ALL
        .iter()
        .map(|n| {
            serde_json::json!({
                "cmd": format!("{:?}", n.cmd),
                "fr": n.fr,
                "en": n.en,
                "about": said::key(n.cmd),
                "words": n.cmd.takes_words(),
            })
        })
        .collect();
    serde_json::Value::Array(all)
}

fn names(cmd: Cmd) -> &'static Names {
    // INVARIANT: `ALL` holds every `Cmd` (a test goes through them all).
    ALL.iter()
        .find(|n| n.cmd == cmd)
        .expect("every command is named")
}

/// What a line typed in the field asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed<'a> {
    /// One of a1pa's commands, and the words after it (trimmed; empty: none).
    Run(Cmd, &'a str),
    /// A prompt template, expanded: the message to send, and the model it asks for, if any.
    Template { text: String, model: Option<String> },
    /// A message, as it goes: `//` at its start sends one `/`.
    Send(Cow<'a, str>),
}

/// What `line` asks for: a1pa's command first, then a template by its name (`templates`), else a
/// message as typed (a CLI's own command among them).
pub fn typed<'a>(line: &'a str, templates: &[Template]) -> Typed<'a> {
    if let Some(rest) = line.strip_prefix("//") {
        // Allocated: the line with its first `/` gone, once per message sent that way.
        return Typed::Send(Cow::Owned(format!("/{rest}")));
    }
    let Some((word, words)) = command_word(line) else {
        return Typed::Send(Cow::Borrowed(line));
    };
    // A command reads one line of words, and one that takes none runs alone: anything more is a
    // message that starts with its name (`/stop doing that`), sent as typed, never lost.
    if let Some(cmd) = Cmd::named(word)
        && !words.contains('\n')
        && (words.is_empty() || cmd.takes_words())
    {
        return Typed::Run(cmd, words);
    }
    if let Some(t) = templates.iter().find(|t| t.name.eq_ignore_ascii_case(word)) {
        return Typed::Template {
            text: t.expand(words),
            // Copied: the message's model outlives the list of templates.
            model: t.model.clone(),
        };
    }
    Typed::Send(Cow::Borrowed(line))
}

/// The word after `/` at the very start of `line` and the words after it; None when the line is
/// no command (`//`, a `/` alone, a path such as `/usr/bin` keeps its slashes in the word).
fn command_word(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let word = &rest[..end];
    if word.is_empty() || word.contains('/') {
        return None;
    }
    Some((word, rest[end..].trim()))
}

/// The commands the conversation's CLI announces (`/review`), and what decides which of them
/// the list offers. Copied: three borrowed values.
#[derive(Clone, Copy, Debug)]
pub struct Cli<'a> {
    /// Its name, as each line says it (`Claude Code`).
    pub name: &'a str,
    pub commands: &'a [alpaa_connectors::OfferedCommand],
    /// Smart-Compact is on in the conversation: the CLI's `/compact` is left out, its context
    /// being a1pa's to compact (docs/MEMORY.md §9 bis).
    pub smart: bool,
}

impl Cli<'_> {
    /// No CLI: no commands of its own.
    pub const NONE: Cli<'static> = Cli {
        name: "",
        commands: &[],
        smart: true,
    };

    /// The commands of the CLI connector `view` runs through (none for another connector),
    /// in a conversation working in `folders` (none: a chat) where Smart-Compact is on or not:
    /// in folders, those it announces there once read (`folders`: the user's own and the
    /// folders' among them), until then and in a chat, those it announces at rest.
    pub fn of<'a>(
        view: Option<&'a crate::ConnectorView>,
        smart: bool,
        folders: &[std::path::PathBuf],
    ) -> Cli<'a> {
        let Some(v) = view.filter(|v| v.config.kind.is_account()) else {
            return Cli::NONE;
        };
        let there = v
            .in_folders
            .iter()
            .find(|f| !folders.is_empty() && f.folders == folders);
        let commands = there.map_or(v.commands.as_slice(), |f| f.commands.as_slice());
        // Smart-Compact on, a turn is a fresh call that starts with the view: the CLI would read
        // a command as words, so none is offered.
        if commands.is_empty() || smart {
            return Cli::NONE;
        }
        Cli {
            name: crate::providers::said::cli_name(v.config.kind),
            commands,
            smart,
        }
    }

    /// Whether the list offers `command`.
    fn offers(&self, command: &str) -> bool {
        !(self.smart && command == "compact")
    }

    /// Whether `line` is one of the CLI's commands the list offers, typed whole (`/review 12`):
    /// it goes to the CLI as typed (`Engine::command_next`).
    pub fn runs(&self, line: &str) -> bool {
        command_word(line)
            .is_some_and(|(word, _)| self.offers(word) && self.commands.iter().any(|c| c.is(word)))
    }
}

/// One line of the list under the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// Its name without the `/`, as the line shows and Tab completes it.
    pub name: String,
    /// What it does.
    pub about: String,
    pub kind: Kind,
}

/// Where a line of the list comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    A1pa(Cmd),
    Template,
    /// The CLI's own, with its name (`Claude Code`).
    Cli(String),
}

/// The list for `field` while its first word is typed after a `/` at its very start (no space
/// yet): those whose name starts with what is typed, case and accents aside, a1pa's first, then
/// the templates, then the CLI's (`cli`). None: the field is no command being typed. A command
/// is shown by the name typed when it matches only its other language's (from three letters).
pub fn offered(field: &str, templates: &[Template], cli: Cli) -> Option<Vec<Offered>> {
    let typed = field.strip_prefix('/')?;
    if typed.starts_with('/') || typed.contains(char::is_whitespace) {
        return None;
    }
    let typed = crate::search::fold(typed);
    let starts = |name: &str| crate::search::fold(name).starts_with(&typed);
    // Allocated: the list, a few dozen lines at most, once per key typed while it shows.
    let mut out: Vec<Offered> = Vec::new();
    for n in ALL {
        let shown = n.cmd.name();
        // The other language's name counts from three letters: a single one would fill the
        // list with words of a language the user does not read.
        let other = typed.chars().count() >= 3;
        let name = if starts(shown) {
            shown
        } else if other && starts(n.fr) {
            n.fr
        } else if other && starts(n.en) {
            n.en
        } else {
            continue;
        };
        out.push(Offered {
            // Allocated: the line owns its words.
            name: name.to_string(),
            about: n.cmd.about().to_string(),
            kind: Kind::A1pa(n.cmd),
        });
    }
    for t in templates.iter().filter(|t| starts(&t.name)) {
        out.push(Offered {
            // Copied: the line owns its words.
            name: t.name.clone(),
            about: t.about.clone(),
            kind: Kind::Template,
        });
    }
    for c in cli.commands.iter().filter(|c| cli.offers(&c.name)) {
        // By its name, else by another name it runs by, as typed (`/rev`: `review`).
        let Some(name) = std::iter::once(&c.name)
            .chain(&c.aliases)
            .find(|n| starts(n))
        else {
            continue;
        };
        out.push(Offered {
            // Copied: the line owns its words.
            name: name.clone(),
            about: c.description.clone(),
            // Copied: the line names its CLI.
            kind: Kind::Cli(cli.name.to_string()),
        });
    }
    // A name typed whole comes first: Enter on `/mode` runs `/mode`, not `/model`.
    out.sort_by_key(|o| crate::search::fold(&o.name) != typed);
    Some(out)
}

/// What a palette lists for `query` when it starts with `/`: a1pa's commands its first word
/// names (as the field's list finds them, in the list's order), and the words after it, for the
/// command chosen; None: a query of another kind. The palette and the field share one registry.
pub fn in_palette(query: &str) -> Option<(Vec<Cmd>, &str)> {
    let query = query.trim_start();
    let (first, rest) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
    let list = offered(first, &[], Cli::NONE)?;
    // Allocated: the commands found, a few at most, once per key typed in the palette.
    let cmds = list
        .into_iter()
        .filter_map(|o| match o.kind {
            Kind::A1pa(cmd) => Some(cmd),
            Kind::Template | Kind::Cli(_) => None,
        })
        .collect();
    Some((cmds, rest.trim()))
}

/// The field once line `chosen` of the list is completed (Tab): its name, then a space when it
/// takes words.
pub fn completed(chosen: &Offered) -> String {
    let words = match chosen.kind {
        Kind::A1pa(cmd) => cmd.takes_words(),
        Kind::Template | Kind::Cli(_) => true,
    };
    // Allocated: the field's new text.
    format!("/{}{}", chosen.name, if words { " " } else { "" })
}

impl crate::Engine {
    /// The user's prompt templates for a conversation in `folders` (`templates`), read where they
    /// are now: a front end asks off its UI thread, a client of the host by the protocol.
    pub fn templates(&self, folders: Vec<std::path::PathBuf>) -> Vec<Template> {
        templates::of(&self.inner.paths.config, &folders)
    }

    /// The next message of conversation `id` with exactly the words `text` is a command of its
    /// CLI (`Cli::runs`), sent to it as typed: in a turn on the agent's own session that sends
    /// that message alone (Smart-Compact off, docs/MEMORY.md §9 bis), the CLI runs it as its own
    /// command; else it goes as the user's words, as any message. Called right before the
    /// message is sent; one line `//` turned into a message never is.
    pub fn command_next(&self, id: &str, text: &str) {
        // Owned: kept until a turn sends the message, keyed by its conversation.
        let next = CliCommand::Next(text.trim().to_string());
        self.inner.cli_commands.lock().insert(id.to_string(), next);
    }
}

/// The command of its CLI a conversation's user sent last (`Engine::command_next`).
pub(crate) enum CliCommand {
    /// Its words, not sent by a turn yet.
    Next(String),
    /// Sent as the message logged at this index: a call of that turn tried again sends it as
    /// typed again, and no other message is ever taken for it (`//` and the same words).
    At(u64),
}

impl crate::Inner {
    /// Whether `news`, the whole text a turn on the agent's own session of conversation `id`
    /// sends (the message logged at `first`), is the command of its CLI the user sent last
    /// (`Engine::command_next`): then it is sent as typed, and the command is that message's.
    pub(crate) fn command_now(&self, id: &str, news: &str, first: u64) -> bool {
        let mut commands = self.cli_commands.lock();
        let Some(c) = commands.get_mut(id) else {
            return false;
        };
        match c {
            CliCommand::At(at) => *at == first,
            CliCommand::Next(text) if text == news.trim() => {
                *c = CliCommand::At(first);
                true
            }
            CliCommand::Next(_) => false,
        }
    }
}

#[cfg(test)]
mod tests;
