//! The commands a conversation's CLI announces in its folders (`ClaudeCodeCli::commands_in`):
//! read with the user's settings and the folders' own, as a call there loads them, they hold
//! the user's commands and skills and the folders' command files, which the read at rest (with
//! nothing of the user's, in a folder of its own) never sees. The list at `/` offers them in a
//! conversation working in those folders (`Cli::of`); a chat keeps the read at rest's, which is
//! what a chat's call loads.
//!
//! Read when a conversation opens, once per minute per set of folders and account.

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

/// How many distinct folder sets remember a recent full-list scan (within `AGAIN`), so a burst of
/// opens in the same folders never rescans every conversation repeatedly.
const SCANNED_KEEP: usize = 64;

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
    /// Folder sets recently scanned across all conversations, latest first (bounded by `SCANNED_KEEP`).
    scanned: Vec<(Vec<PathBuf>, Instant)>,
}

struct Kept {
    folders: Vec<PathBuf>,
    /// None until a read answers.
    commands: Option<Vec<OfferedCommand>>,
    /// When a read was last asked for (one under way counts).
    asked: Instant,
}

impl Folders {
    /// Whether `connector`'s commands in `folders` were already asked within `AGAIN`.
    fn is_fresh(&self, connector: &str, folders: &[PathBuf], now: Instant) -> bool {
        self.by.get(connector).is_some_and(|kept| {
            kept.iter()
                .any(|k| k.folders == folders && now.saturating_duration_since(k.asked) < AGAIN)
        })
    }

    /// Whether `folders` has not been scanned across the full conversation list within `AGAIN`.
    /// When true, records `now` so concurrent or repeated opens in the same folders skip rescanning.
    fn needs_scan(&mut self, folders: &[PathBuf], now: Instant) -> bool {
        match self.scanned.iter().position(|(f, _)| f == folders) {
            Some(k) if now.saturating_duration_since(self.scanned[k].1) < AGAIN => false,
            Some(k) => {
                let mut again = self.scanned.remove(k);
                again.1 = now;
                self.scanned.insert(0, again);
                true
            }
            None => {
                // Owned: bounded LRU of folder sets recently scanned across all conversations.
                self.scanned.insert(0, (folders.to_vec(), now));
                self.scanned.truncate(SCANNED_KEEP);
                true
            }
        }
    }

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
                if kept.len() > KEEP {
                    // Evicted folder sets must also drop from `scanned` so another connector in
                    // those folders is not skipped when re-opened within `AGAIN`.
                    // Allocated: at most one evicted folder list (bounded by insertion of 1).
                    let evicted: Vec<Vec<PathBuf>> =
                        kept.drain(KEEP..).map(|k| k.folders).collect();
                    self.scanned.retain(|(f, _)| !evicted.contains(f));
                }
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
    /// Conversation `id` opens: the commands its CLI announces in
    /// its folders are read unless read lately. Never blocks.
    pub(crate) fn read_commands_of(self: &Arc<Self>, id: &str) {
        let Some(reader) = self.commands.get() else {
            return;
        };
        // Cloned: the conversation's few folder paths, out of the lock; empty folders return early.
        let folders = match self.convs.lock().get(id) {
            Some(m) if !m.folders.is_empty() => m.folders.clone(),
            _ => return,
        };
        let now = Instant::now();
        // Check the handful of account connectors before scanning every conversation:
        // if none exist or every one is already fresh for `folders`, nothing will be read.
        let any_due = {
            let cfg = self.config.read();
            let fc = self.folder_commands.lock();
            cfg.connectors
                .iter()
                .any(|c| c.kind.is_account() && !fc.is_fresh(&c.id, &folders, now))
        };
        if !any_due {
            return;
        }
        let default = self.default_pick().map(|p| p.connector);
        // Allocated: the few connectors read for, out of the conversations' lock.
        let mut connectors: Vec<String> = Vec::new();
        if self.folder_commands.lock().needs_scan(&folders, now) {
            for m in self.convs.lock().iter() {
                if m.folders != folders {
                    continue;
                }
                let connector = m.pick.as_ref().map(|p| &p.connector).or(default.as_ref());
                if let Some(c) = connector.filter(|c| !connectors.contains(c)) {
                    // Cloned: one connector's id, read for below.
                    connectors.push(c.clone());
                }
            }
        } else if let Some(c) = self
            .convs
            .lock()
            .get(id)
            .filter(|m| m.folders == folders)
            .and_then(|m| {
                // Cloned: this conversation's connector id when `folders` was already scanned.
                m.pick.as_ref().map(|p| p.connector.clone()).or(default)
            })
        {
            connectors.push(c);
        }
        self.spawn_folder_reads(reader, &folders, connectors, now);
    }

    fn spawn_folder_reads(
        self: &Arc<Self>,
        reader: &crate::connect::CommandReader,
        folders: &[PathBuf],
        connectors: Vec<String>,
        now: Instant,
    ) {
        for id in connectors {
            // Cloned: connector config moves into the async read task out of the config lock.
            let Some(c) = self.config.read().connector(&id).cloned() else {
                continue;
            };
            if !c.kind.is_account() || !self.folder_commands.lock().ask(&id, folders, now) {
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

    #[test]
    fn needs_scan_suppresses_repeats_and_is_fresh_matches_window() {
        let mut f = Folders::default();
        let t = Instant::now();
        let a = [PathBuf::from("a")];
        assert!(!f.is_fresh("c", &a, t));
        assert!(f.ask("c", &a, t));
        assert!(f.is_fresh("c", &a, t + Duration::from_secs(10)));
        assert!(!f.is_fresh("c", &a, t + AGAIN));

        assert!(f.needs_scan(&a, t));
        assert!(!f.needs_scan(&a, t + Duration::from_secs(10)));
        assert!(f.needs_scan(&a, t + AGAIN));

        for k in 0..SCANNED_KEEP {
            assert!(f.needs_scan(&[PathBuf::from(format!("dir-{k}"))], t + AGAIN));
        }
        assert!(
            f.needs_scan(&a, t + AGAIN),
            "evicted past SCANNED_KEEP: scanned anew"
        );

        // Evicting `a` from `by["c"]` past KEEP must also drop `a` from `scanned`.
        assert!(f.ask("c", &a, t + AGAIN));
        assert!(!f.needs_scan(&a, t + AGAIN));
        for k in 0..KEEP {
            assert!(f.ask("c", &[PathBuf::from(format!("keep-{k}"))], t + AGAIN));
        }
        assert!(
            f.needs_scan(&a, t + AGAIN),
            "evicting `a` past KEEP must invalidate its `scanned` entry"
        );
    }
}
