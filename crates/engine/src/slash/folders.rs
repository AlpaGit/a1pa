//! The commands a conversation's CLI announces in its folders (`ClaudeCodeCli::commands_in`):
//! read with the user's settings and the folders' own, as a call there loads them, they hold
//! the user's commands and skills and the folders' command files, which the read at rest (with
//! nothing of the user's, in a folder of its own) never sees. The list at `/` offers them in a
//! conversation working in those folders (`Cli::of`); a chat keeps the read at rest's, which is
//! what a chat's call loads.
//!
//! Read when a conversation working in folders opens or turns Smart-Compact off, so the list is
//! ready before `/` is typed: only for an account a conversation in those folders runs on with
//! Smart-Compact off (the CLI's commands are offered nowhere else), at most once a minute for
//! the same folders, with no model call. Kept in memory, the latest few per connector, and sent
//! with its view.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_connectors::OfferedCommand;
use serde::{Deserialize, Serialize};

use crate::Inner;

/// How long the commands of the same folders stand before a conversation opening reads them again.
const AGAIN: Duration = Duration::from_secs(60);

/// How many folders' commands are kept per connector: those of the conversations shown at once.
const KEEP: usize = 4;

/// The commands a connector's CLI announces in a conversation's `folders` (cloned with its
/// connector's view, which every front end is sent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderCommands {
    pub folders: Vec<PathBuf>,
    pub commands: Vec<OfferedCommand>,
}

/// Per connector, the folders read or being read, the latest asked first.
#[derive(Default)]
pub struct Folders {
    by: HashMap<String, Vec<Kept>>,
}

struct Kept {
    folders: Vec<PathBuf>,
    /// None until a read answers.
    commands: Option<Vec<OfferedCommand>>,
    /// When a read was last asked for (one under way counts).
    asked: Instant,
}

impl Folders {
    /// Whether `connector`'s commands in `folders` are to be read now (never asked, or not
    /// within `AGAIN`): if so, the read counts as asked from `now`.
    fn ask(&mut self, connector: &str, folders: &[PathBuf], now: Instant) -> bool {
        // Allocated: a connector's first folders only, kept for the run.
        let kept = self.by.entry(connector.to_string()).or_default();
        match kept.iter().position(|k| k.folders == folders) {
            Some(k) if now.saturating_duration_since(kept[k].asked) < AGAIN => false,
            Some(k) => {
                let mut again = kept.remove(k);
                again.asked = now;
                kept.insert(0, again);
                true
            }
            None => {
                kept.insert(
                    0,
                    Kept {
                        // Owned: kept for the run, the folders a read is for.
                        folders: folders.to_vec(),
                        commands: None,
                        asked: now,
                    },
                );
                kept.truncate(KEEP);
                true
            }
        }
    }

    /// What a read of `connector`'s commands in `folders` answered; true when that changes
    /// what its view offers.
    fn answered(
        &mut self,
        connector: &str,
        folders: &[PathBuf],
        commands: Vec<OfferedCommand>,
    ) -> bool {
        let Some(k) = self
            .by
            .get_mut(connector)
            .and_then(|kept| kept.iter_mut().find(|k| k.folders == folders))
        else {
            return false;
        };
        let changed = k.commands.as_ref() != Some(&commands);
        k.commands = Some(commands);
        changed
    }

    /// What `connector`'s view carries: every folders' commands read.
    pub(crate) fn of(&self, connector: &str) -> Vec<FolderCommands> {
        let kept = self.by.get(connector).into_iter().flatten();
        kept.filter_map(|k| {
            Some(FolderCommands {
                // Copied into each view: the front ends own what they are sent.
                folders: k.folders.clone(),
                commands: k.commands.clone()?,
            })
        })
        .collect()
    }
}

impl crate::Engine {
    /// From now on, reads the commands an account's CLI announces in a conversation's folders
    /// with `reader` (the app passes `connect::command_reader()`), when one working there opens.
    /// Asked again, it changes nothing.
    pub fn read_commands(&self, reader: crate::connect::CommandReader) {
        let _ = self.inner.commands.set(reader);
    }
}

impl Inner {
    /// Conversation `id` opens, or turns Smart-Compact off: the commands its CLI announces in
    /// its folders are read (`read_folder_commands`).
    pub(crate) fn read_commands_of(self: &Arc<Self>, id: &str) {
        if self.commands.get().is_none() {
            return;
        }
        // Cloned: the folders, out of the conversations' lock (one or two short paths).
        let folders = self.convs.lock().get(id).map(|m| m.folders.clone());
        if let Some(folders) = folders {
            self.read_folder_commands(&folders);
        }
    }

    /// The commands the CLI of each account a conversation working in `folders` runs on with
    /// Smart-Compact off announces there are read, unless read lately; their views follow.
    /// Never blocks.
    fn read_folder_commands(self: &Arc<Self>, folders: &[PathBuf]) {
        let Some(reader) = self.commands.get() else {
            return;
        };
        if folders.is_empty() {
            return;
        }
        let global = self.config.read().smart_compact();
        let default = self.default_pick().map(|p| p.connector);
        // Allocated: the few connectors read for, out of the conversations' lock.
        let mut connectors: Vec<String> = Vec::new();
        for m in self.convs.lock().iter() {
            if m.folders != folders || crate::smart::compacts(m, global) {
                continue;
            }
            let connector = m.pick.as_ref().map(|p| &p.connector).or(default.as_ref());
            if let Some(c) = connector.filter(|c| !connectors.contains(c)) {
                // Cloned: one connector's id, read for below.
                connectors.push(c.clone());
            }
        }
        for id in connectors {
            let Some(c) = self.config.read().connector(&id).cloned() else {
                continue;
            };
            if !c.kind.is_account()
                || !self
                    .folder_commands
                    .lock()
                    .ask(&id, folders, Instant::now())
            {
                continue;
            }
            // Shared with the read, which outlives this call; folders owned by it alike.
            let (inner, reader) = (Arc::clone(self), Arc::clone(reader));
            let folders = folders.to_vec();
            self.rt.spawn(async move {
                // Its CLI is started with the user's login shell's environment.
                crate::login_env::ready().await;
                // Owned: the read keeps its folders.
                let read = reader(&c, &inner.paths, folders.clone());
                match read.await {
                    Some(Ok(commands)) => {
                        let changed = inner
                            .folder_commands
                            .lock()
                            .answered(&id, &folders, commands);
                        if changed {
                            inner.emit_connectors();
                        }
                    }
                    Some(Err(why)) => {
                        tracing::debug!("connector {id}: its commands in a folder: {why}")
                    }
                    None => {}
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str) -> OfferedCommand {
        OfferedCommand {
            name: name.into(),
            ..OfferedCommand::default()
        }
    }

    /// The same folders are read once a minute at most; an answer is offered once it comes, and
    /// only the latest few folders are kept.
    #[test]
    fn folders_are_read_once_a_minute_and_the_latest_kept() {
        let mut f = Folders::default();
        let t = Instant::now();
        let a = [PathBuf::from("a")];
        assert!(f.ask("c", &a, t));
        assert!(f.of("c").is_empty(), "nothing offered before the answer");
        assert!(
            !f.ask("c", &a, t + Duration::from_secs(10)),
            "a read under way"
        );
        assert!(f.answered("c", &a, vec![command("pineapple")]));
        assert!(
            !f.answered("c", &a, vec![command("pineapple")]),
            "the same: no change"
        );
        assert_eq!(f.of("c")[0].commands[0].name, "pineapple");
        assert!(f.ask("c", &a, t + AGAIN), "read again after a minute");
        for k in 0..KEEP {
            assert!(f.ask("c", &[PathBuf::from(format!("other {k}"))], t));
        }
        assert!(f.ask("c", &a, t + AGAIN), "the oldest left out: read anew");
        assert!(f.of("other").is_empty(), "another connector's are its own");
    }
}
