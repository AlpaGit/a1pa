//! A line the user starts with `!` in a composer (AGENTS.md §3): a shell command, run in the
//! conversation's working folder (its first; the personal folder for one that has none), never
//! a message to a model. While it runs it shows near the composer as the background work does
//! (`jobs`), with the end of its output and a stop; a conversation's Stop stops it too. Its end
//! is logged as a `work` message, "[Shell] …" (`prompt`), through the conversation's mail
//! (`subchats::mail`: written to the meta first, never lost, never logged twice), and it opens
//! no turn: it waits whole for the user's next message (the running call takes it between two
//! tool calls). `!!` sends a line that starts with `!`.

mod kept;
pub mod prompt;
mod run;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::Inner;
use crate::conversations::Out;
use crate::drafts::Writer;

pub(crate) use prompt::longest_run;
pub(crate) use run::{Interpreter, Shells, command, shell};

/// The source the user's commands are told to the background work under (`jobs`): no CLI's
/// process number, which counts up from 1.
pub(crate) const SOURCE: u64 = u64::MAX;

/// What a line the user sends is.
#[derive(Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// `!git status`: the command, without its `!` nor the blanks around it.
    Command(&'a str),
    /// `!!wow`: a message that starts with `!`, its first `!` taken off.
    Escaped(&'a str),
    /// Any other line, a `!` alone among them: a message as typed.
    Text,
}

/// What `text`, as a composer sends it, is.
pub fn line(text: &str) -> Line<'_> {
    let Some(rest) = text.strip_prefix('!') else {
        return Line::Text;
    };
    if rest.starts_with('!') {
        return Line::Escaped(rest);
    }
    match rest.trim() {
        "" => Line::Text,
        command => Line::Command(command),
    }
}

/// The hint under a composer whose line `text` is a command: where Enter runs it (`folder`: the
/// conversation's first, None: the personal folder). None for any other line, and for one with
/// files joined (it goes as a message). A room runs nothing: its composer asks for no hint.
pub fn hint(text: &str, files: bool, folder: Option<&std::path::Path>) -> Option<String> {
    if files || !matches!(line(sent_start(text)), Line::Command(_)) {
        return None;
    }
    Some(match folder {
        // Allocated: the hint, made at each drawing while the line is a command (a short line).
        Some(f) => {
            // A drive's or the system's root has no name of its own: its path says it.
            let name = f
                .file_name()
                .map_or_else(|| f.to_string_lossy(), |n| n.to_string_lossy());
            said::runs_in().replace("{folder}", &name)
        }
        None => said::runs_at_home().to_string(),
    })
}

/// A message's text going back to a field (a stop, a queued message taken back to edit): one that
/// starts with `!`, which went as a message, gets its escape back, so sending it again sends it
/// as it went, never runs it.
pub(crate) fn back_to_field(text: String) -> String {
    match line(&text) {
        // Allocated: the text with its escape, once it goes back.
        Line::Command(_) | Line::Escaped(_) => format!("!{text}"),
        Line::Text => text,
    }
}

/// Where a composer's text starts as it is sent: past its leading blank lines, the indentation
/// of its first line kept (`conversations::as_sent`).
fn sent_start(text: &str) -> &str {
    let mut rest = text;
    while let Some(k) = rest.find('\n') {
        if !rest[..k].trim().is_empty() {
            break;
        }
        rest = &rest[k + 1..];
    }
    rest
}

pub mod said {
    /// The hint's words, as functions in the interface's language.
    macro_rules! words {
        ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
            $(
                $(#[$meta])*
                pub fn $name() -> &'static str {
                    match crate::lang::current() {
                        crate::lang::Lang::Fr => $fr,
                        crate::lang::Lang::En => $en,
                    }
                }
            )*

            /// Every text by name, in French and in English.
            pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
        };
    }

    words! {
        /// The composer's main button, for such a line.
        run { fr: "Lancer la commande", en: "Run the command" }
        /// Under a composer whose line starts with `!`: where Enter runs it.
        runs_in { fr: "Entrée lance la commande dans {folder}", en: "Enter runs the command in {folder}" }
        runs_at_home {
            fr: "Entrée lance la commande dans ton dossier personnel",
            en: "Enter runs the command in your personal folder",
        }
    }
}

impl Inner {
    /// The message `out` the user sends to conversation `id`, to go on its way; None when it is
    /// a command (`line`), now running. A message with files, and any line of a room (which runs
    /// nothing), goes as typed. `from`: the client's call that sent it (`chat::again`), kept
    /// with its command until the command's end is logged.
    pub(crate) fn bang(
        self: &Arc<Self>,
        w: Writer,
        id: &str,
        out: Out,
        from: Option<(u64, u64)>,
    ) -> Option<Out> {
        if self.is_room(id) {
            return Some(out);
        }
        match line(&out.text) {
            Line::Text => Some(out),
            Line::Command(_) if !out.files.is_empty() => Some(out),
            Line::Escaped(rest) => Some(Out {
                // Owned: the message goes on with its first `!` off.
                text: rest.to_string(),
                files: out.files,
            }),
            Line::Command(command) => {
                // Sent: the draft it was typed in is empty from now on, as for a message.
                self.sent_draft(w, id);
                run::start(self, id, command, from);
                None
            }
        }
    }

    /// Conversation `id`'s commands stopped (its Stop): each one's end is logged as stopped.
    pub(crate) fn stop_commands(&self, id: &str) {
        self.shells.stop_all(id);
    }

    /// The clients' calls whose commands an earlier run of the host had at work in conversation
    /// `id` when it stopped (a crash): those commands ended with it, guarded to die with it. A
    /// call sent again here runs nothing a second time; the trace leaves the meta. Those this run
    /// started stay. Returns true when `Meta::ran` changed.
    pub(crate) fn commands_left(&self, id: &str) -> bool {
        let mut convs = self.convs.lock();
        if convs.get(id).is_none_or(|m| m.ran.is_empty()) {
            return false;
        }
        let mut changed = false;
        convs.update(id, |m| {
            let before = m.ran.len();
            m.ran.retain(|call| {
                if self.shells.has_call(call) {
                    return true;
                }
                tracing::info!("conversation {id}: a client's command ended with an earlier host");
                self.logged_calls.lock().add(*call);
                false
            });
            changed = m.ran.len() != before;
        });
        changed
    }
}
