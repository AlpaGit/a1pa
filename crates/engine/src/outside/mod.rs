//! a1pa's conversations for an agent started outside a1pa (Claude Code or Codex in a terminal):
//! an MCP server on stdio, that the agent's CLI starts as `a1pa --a1pa-mcp`. Nothing listens on
//! the network: the CLI and this process speak through pipes. This process is a front end of the
//! data folder, as a terminal is (`host::Front`), but a client only: of the engine that runs (in
//! the window, else in a terminal), let in by the folder's token it reads beside the port. While
//! no a1pa is open, its tools say so. So what an agent reads is what a1pa holds, and what it sends
//! is logged once, by the one engine.
//!
//! Three tools: the conversations (`list_conversations`), one read word for word a page at a
//! time (`read_conversation`), and a message sent to one as the user's own words, answered there
//! as any other (`send_message`; without a conversation, a new one starts with it).
//!
//! The CLI is tied to it by the user, with the command a1pa shows (`command`): a1pa never writes
//! in a CLI's settings. A CLI that a1pa itself runs for a turn never offers these tools (it would
//! write in its own conversation): its call says so (`OUTSIDE`, `INSIDE`), and a server started
//! by it anyway serves none.

mod read;
mod rpc;
mod stdio;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_connectors::{INSIDE, OUTSIDE};
pub use read::Read;

use crate::config::Paths;
use crate::host::{Front, FrontEvent};

/// The argument that makes a1pa this server (its window's and its terminal's programs alike).
pub const ARG: &str = "--a1pa-mcp";

/// Runs the server until the CLI closes its input: what this process's `main` returns.
pub fn main() -> i32 {
    // First, before any thread: the protocol's pipes are its own (`stdio`).
    let (input, output) = match stdio::take() {
        Ok(pipes) => pipes,
        Err(e) => {
            eprintln!("a1pa: no standard pipes for the MCP protocol: {e}");
            return 1;
        }
    };
    let data = data(std::env::args_os().skip(1));
    // Warnings to the data folder, the rest in memory: the protocol has its pipes alone.
    crate::logs::install(&data, false);
    if std::env::var_os(INSIDE).is_some() {
        // Started by a CLI a1pa runs for a turn, which loaded the user's servers: nothing to
        // offer it, and no front end started on the folder for it.
        return ended(rpc::serve(BufReader::new(input), output, None));
    }
    // Shared with the front end's sink, which tells it where the link stands.
    let linked = Arc::new(rpc::Linked::default());
    let told = Arc::clone(&linked);
    // A client only: the engine runs in a1pa's window or terminal, never in a process the CLI
    // starts and stops unseen (with a phone's routes, turns resumed, in no one's sight).
    let front = Front::client(&data, move |ev| {
        if let FrontEvent::Link(state) = ev {
            told.now(state);
        }
    });
    let served = rpc::serve(BufReader::new(input), output, Some((&front, &linked)));
    // What no host took yet is kept on disk for the next one (`outbox`).
    front.quit();
    ended(served)
}

fn ended(served: std::io::Result<()>) -> i32 {
    match served {
        Ok(()) => 0,
        Err(e) => {
            tracing::warn!("the conversations' MCP server stopped: {e}");
            1
        }
    }
}

/// The data folder the command names (`--data <folder>`), else the one a1pa finds as it starts.
fn data(mut args: impl Iterator<Item = OsString>) -> PathBuf {
    while let Some(arg) = args.next() {
        if arg == "--data"
            && let Some(dir) = args.next()
        {
            return PathBuf::from(dir);
        }
    }
    Paths::detect().data
}

/// The CLIs an outside agent runs in, as `command` ties them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    ClaudeCode,
    Codex,
}

/// The command that ties `cli` to this server, for the user to run in a terminal of this
/// computer: `exe` is this program, `data` the folder this run of a1pa keeps its data in (the
/// server joins the same, whatever the CLI's environment). Each CLI's own `mcp add`, as its
/// documentation gives it; for every project of the user (Claude Code's user scope; Codex's
/// settings are the user's already).
pub fn command(cli: Cli, exe: &Path, data: &Path) -> String {
    command_for(cli, exe, data, cfg!(windows))
}

fn command_for(cli: Cli, exe: &Path, data: &Path, windows: bool) -> String {
    // Quoted under Windows: PowerShell runs a CLI installed by npm through a script, and a bare
    // `--` there ends the script's own parameters, never reaching the CLI.
    let end = if windows { "\"--\"" } else { "--" };
    let word = |p: &Path| quoted(&p.to_string_lossy(), windows);
    // Allocated: the command's words, once when the page is made.
    let server = format!("{end} {} {ARG} --data {}", word(exe), word(data));
    match cli {
        Cli::ClaudeCode => format!("claude mcp add --scope user {OUTSIDE} {server}"),
        Cli::Codex => format!("codex mcp add {OUTSIDE} {server}"),
    }
}

/// A path as the user's shell reads it: under Windows in double quotes (PowerShell and cmd
/// alike), elsewhere in single quotes when it holds more than plain characters.
fn quoted(word: &str, windows: bool) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:@%,=".contains(c);
    // Allocated: the word as the shell reads it.
    if windows {
        format!("\"{word}\"")
    } else if word.chars().all(plain) && !word.is_empty() {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Its words in the settings, in French and in English (AGENTS.md §9): each in both, or it does
/// not build.
pub mod said {
    use crate::lang::{Lang, current};

    pub fn outside_title() -> &'static str {
        match current() {
            Lang::Fr => "Agents lancés hors d'a1pa",
            Lang::En => "Agents started outside a1pa",
        }
    }

    pub fn outside_body() -> &'static str {
        match current() {
            Lang::Fr => {
                "Claude Code ou Codex, lancés dans un terminal, peuvent lire tes conversations et y écrire. Lance une fois la commande de ton CLI dans un terminal de cet ordinateur : tant qu'a1pa est ouvert, ton CLI y trouve tes conversations, sans rien ouvrir sur le réseau."
            }
            Lang::En => {
                "Claude Code or Codex, started in a terminal, can read your conversations and write in them. Run your CLI's command once in a terminal of this computer: while a1pa is open, your CLI finds your conversations there, opening nothing on the network."
            }
        }
    }
}
