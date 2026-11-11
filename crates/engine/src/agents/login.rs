//! An agent's sign-in: its own, in a terminal of its own where it asks what it needs (the
//! connection stays the agent's, docs/CONNECTORS.md §1.4), then the agent read again, which
//! lets what waited on it go once it answers.

use std::collections::HashSet;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;

use alpaa_connectors::ReadFailure;

use super::{config, preset};
use crate::Inner;
use crate::config::ConnectorConfig;
use crate::servers::Listing;

/// How often a sign-in that cannot be waited on (a terminal app that hands the command to a
/// window and returns) is checked, by reading the agent (no model call), and for how long.
const EVERY: Duration = Duration::from_secs(5);
const UNTIL: Duration = Duration::from_secs(15 * 60);

/// The agents whose sign-in is being watched now (one engine per process: one set).
fn watched() -> &'static Mutex<HashSet<String>> {
    static WATCHED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    WATCHED.get_or_init(|| Mutex::new(HashSet::new()))
}

/// The sign-ins by the protocol running now, by connector, each with what stops it.
type Running = Mutex<std::collections::HashMap<String, (u64, tokio_util::sync::CancellationToken)>>;

fn by_protocol() -> &'static Running {
    static RUNNING: OnceLock<Running> = OnceLock::new();
    RUNNING.get_or_init(Mutex::default)
}

/// An agent's sign-in watched, until dropped: the watch ends, or its task is dropped with the
/// engine, and the agent can be watched again.
struct Watch(String);

impl Watch {
    /// None: that agent's sign-in is watched already (a second click opened another terminal;
    /// the watch under way sees it too).
    fn start(id: &str) -> Option<Watch> {
        // Owned: the set and the guard each keep the id while it is watched.
        watched()
            .lock()
            .insert(id.to_string())
            .then(|| Watch(id.to_string()))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        watched().lock().remove(&self.0);
    }
}

/// What agent `c` runs to sign its user in: its preset's sign-in while it runs the preset's
/// program (a command the user changed may sign in otherwise), else its own command alone (most
/// ask how to sign in on a first run), in the user's home folder. None: not an agent, or its
/// program is not on this machine.
pub fn login_command(c: &ConnectorConfig) -> Option<Command> {
    let a = c.agent.as_ref()?;
    let preset = a
        .preset
        .as_deref()
        .and_then(preset)
        .filter(|p| p.command == a.command);
    let (program, args): (&str, &[&str]) = match preset.and_then(|p| p.login) {
        Some((program, args)) => (program, args),
        None => (a.command.as_str(), &[]),
    };
    let found = alpaa_connectors::find_program(program)?;
    let mut cmd = Command::new(found);
    // The login shell's variables (macOS, Linux), then the agent's own over them.
    cmd.args(args)
        .envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        .envs(&a.env);
    if let Some(dirs) = directories::BaseDirs::new() {
        cmd.current_dir(dirs.home_dir());
    }
    Some(cmd)
}

impl Inner {
    /// Runs agent `c`'s sign-in in a terminal of its own, then reads the agent again once it
    /// closes (or, where the terminal app hands it to a window, once the agent no longer asks
    /// for a sign-in). Why it could not start shows on the agent's card.
    pub(crate) fn login_agent(self: &Arc<Self>, c: ConnectorConfig) {
        let inner = Arc::clone(self);
        self.rt.spawn(async move { inner.sign_in(&c).await });
    }

    /// The sign-in itself: the terminal, then the agent read again.
    async fn sign_in(self: &Arc<Self>, c: &ConnectorConfig) {
        // An agent of the registry (a program a1pa fetched, a package it starts) has no
        // sign-in command of its own: the protocol signs it in, in the browser. A second click
        // starts it anew (a tab closed, a sign-in that went nowhere), the first one ended.
        if c.agent.as_ref().is_some_and(|a| a.registry.is_some()) {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let stop = tokio_util::sync::CancellationToken::new();
            // Owned: the map keeps the connector's id, and a handle on the stop, while it runs.
            let before = by_protocol().lock().insert(c.id.clone(), (n, stop.clone()));
            if let Some((_, before)) = before {
                before.cancel();
            }
            let agent = config(c);
            let got = alpaa_connectors::sign_in_agent(&agent, platform::browse, stop.clone()).await;
            {
                let mut running = by_protocol().lock();
                if running.get(&c.id).is_some_and(|(at, _)| *at == n) {
                    running.remove(&c.id);
                }
            }
            if stop.is_cancelled() {
                return;
            }
            match got {
                Err(ReadFailure::Missing) => self.listing_failed(&c.id, Listing::Missing),
                Err(ReadFailure::Said(why)) => self.listing_failed(&c.id, Listing::Failed(why)),
                // Signed in, or it ended without a word: its read says where it stands.
                _ => self.refresh_models(&c.id),
            }
            return;
        }
        // The program is looked for in the PATH here, off the interface's thread; the settings
        // copied for that thread.
        let lookup = c.clone();
        let found = tokio::task::spawn_blocking(move || login_command(&lookup)).await;
        let Ok(Some(cmd)) = found else {
            self.listing_failed(&c.id, Listing::Missing);
            return;
        };
        let Some((mut term, waits)) = platform::terminal(cmd) else {
            tracing::warn!("{}: no terminal to sign in from", c.id);
            self.listing_failed(&c.id, Listing::NoTerminal);
            return;
        };
        // Waited on either way: a terminal app that hands the command over returns at once.
        let ran = tokio::task::spawn_blocking(move || term.spawn()?.wait().map(|_| ())).await;
        match ran {
            Ok(Ok(())) if waits => self.refresh_models(&c.id),
            Ok(Ok(())) => self.watch_sign_in(c).await,
            // Owned: the system's words, shown on the card.
            Ok(Err(e)) => self.listing_failed(&c.id, Listing::Failed(e.to_string())),
            Err(e) => self.listing_failed(&c.id, Listing::Failed(e.to_string())),
        }
    }

    /// Reads agent `c` every few seconds, as its settings are then (a command changed meanwhile
    /// is the one tried), until it no longer asks for a sign-in, then reads it into its card
    /// (which lets what waited on it go). Removed meanwhile: the watch ends.
    async fn watch_sign_in(self: &Arc<Self>, c: &ConnectorConfig) {
        let Some(_watch) = Watch::start(&c.id) else {
            return;
        };
        let start = tokio::time::Instant::now();
        while start.elapsed() < UNTIL {
            tokio::time::sleep(EVERY).await;
            // Copied: the settings are read out of the lock, for the read that follows.
            let Some(now) = self.config.read().connector(&c.id).cloned() else {
                return;
            };
            match super::read(&now).await {
                Err(ReadFailure::SignIn(_)) => continue,
                _ => break,
            }
        }
        self.refresh_models(&c.id);
    }
}

/// Opens `target`, a web address or a folder, as the system opens it (the browser, the file
/// manager).
pub fn open_in_system(target: &str) {
    platform::browse(target);
}

#[cfg(windows)]
mod platform {
    use std::process::Command;

    /// Opens web address `url` in the user's browser, as a link clicked would.
    pub(super) fn browse(url: &str) {
        let mut cmd = Command::new("rundll32");
        cmd.args(["url.dll,FileProtocolHandler", url]);
        if let Err(e) = cmd.spawn() {
            tracing::warn!("the browser could not be opened: {e}");
        }
    }

    /// The command in a console of its own, which closes with it: it can be waited on.
    pub(super) fn terminal(mut cmd: Command) -> Option<(Command, bool)> {
        crate::connect::own_console(&mut cmd);
        Some((cmd, true))
    }
}

#[cfg(not(windows))]
mod platform {
    use std::process::Command;

    /// Opens web address `url` in the user's browser, as a link clicked would.
    pub(super) fn browse(url: &str) {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(e) = Command::new(opener).arg(url).spawn() {
            tracing::warn!("the browser could not be opened: {e}");
        }
    }

    /// A word for a POSIX shell: quoted, a quote in it closed and escaped.
    #[cfg(any(target_os = "macos", test))]
    fn quoted(word: &str) -> String {
        format!("'{}'", word.replace('\'', r"'\''"))
    }

    /// The command as words (`env K=V program args`): a terminal app may start it from a server
    /// of its own, which does not pass our environment on.
    fn words(cmd: &Command) -> Vec<String> {
        // Owned words: each is quoted or handed to another process.
        let env = cmd
            .get_envs()
            .filter_map(|(k, v)| Some(format!("{}={}", k.to_str()?, v?.to_str()?)));
        let mut words: Vec<String> = Vec::new();
        let env: Vec<String> = env.collect();
        if !env.is_empty() {
            words.push("env".into());
            words.extend(env);
        }
        words.push(cmd.get_program().to_string_lossy().into_owned());
        words.extend(cmd.get_args().map(|a| a.to_string_lossy().into_owned()));
        words
    }

    /// A Terminal window that runs the command: AppleScript hands it over and returns, so it
    /// cannot be waited on.
    #[cfg(target_os = "macos")]
    pub(super) fn terminal(cmd: Command) -> Option<(Command, bool)> {
        let dir = cmd
            .get_current_dir()
            .map(|d| d.to_string_lossy().into_owned());
        // The shell line, then the AppleScript string around it.
        let mut line: Vec<String> = dir.iter().map(|d| format!("cd {} &&", quoted(d))).collect();
        line.extend(words(&cmd).iter().map(String::as_str).map(quoted));
        let line = line.join(" ").replace('\\', r"\\").replace('"', "\\\"");
        let mut osa = Command::new("osascript");
        osa.args([
            "-e",
            &format!("tell application \"Terminal\" to do script \"{line}\""),
            "-e",
            "tell application \"Terminal\" to activate",
        ]);
        Some((osa, false))
    }

    /// The first terminal app found: the user's own (`TERMINAL`), the system's choice, then
    /// the common ones. Most hand the command to a window and return: not waited on.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn terminal(cmd: Command) -> Option<(Command, bool)> {
        let user = std::env::var("TERMINAL")
            .ok()
            .filter(|t| !t.trim().is_empty());
        let known = [
            "x-terminal-emulator",
            "gnome-terminal",
            "konsole",
            "xfce4-terminal",
            "xterm",
        ];
        let app = user
            .iter()
            .map(String::as_str)
            .chain(known)
            .find(|t| alpaa_connectors::find_program(t).is_some())?;
        // Its flag by its name, wherever it is (`/usr/bin/gnome-terminal`).
        let name = std::path::Path::new(app)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(app);
        let mut term = Command::new(app);
        if let Some(dir) = cmd.get_current_dir() {
            term.current_dir(dir);
        }
        // Each takes the command's words after its own flag.
        term.arg(match name {
            "gnome-terminal" => "--",
            "xfce4-terminal" => "-x",
            _ => "-e",
        });
        term.args(words(&cmd));
        Some((term, false))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A word with a quote or a blank reaches the shell whole.
        #[test]
        fn a_word_reaches_the_shell_whole() {
            assert_eq!(quoted("it's here"), r"'it'\''s here'");
            let mut cmd = Command::new("/bin/agent");
            cmd.arg("--acp").env("KEY", "v 1");
            assert_eq!(words(&cmd), ["env", "KEY=v 1", "/bin/agent", "--acp"]);
        }
    }
}
