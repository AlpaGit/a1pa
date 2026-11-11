//! The folders the conversation shown works in, changed from any of their three places (the
//! folder chip over the field, "Work in a folder" in the "+" menu, the git panel's folder menu),
//! by one path: the system's folder picker, a recent folder, one untied. What leaves the list
//! is offered back for a moment (`Change::Unlinked`, AGENTS.md §3: undo rather than confirm).
//! From the empty screen, a folder picked makes the conversation, in it, before anything is sent.

use std::path::PathBuf;

use alpaa_engine::git::Op;
use alpaa_engine::plus::folders::chosen;
use gpui::{Context, PathPromptOptions};

use super::{Change, Model};

/// What a folder picked from the system's picker does to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// It becomes the folder the conversation works in (the first), the others beside it.
    Choose,
    /// It is added after the others (several at once).
    Add,
    /// It takes the place of the folder the git panel shows (gone, unreadable).
    Replace,
}

impl Model {
    /// The system's folder picker, then what `how` does with what is picked.
    pub fn pick_folders(&mut self, how: Pick, cx: &mut Context<Model>) {
        // The conversation, and the folder a Replace replaces, as they are now: the picker is
        // not modal everywhere, and another interface may switch meanwhile. Copied: the task
        // outlives the borrow.
        let id = self.current.clone();
        let old = match how {
            Pick::Replace => self.folder(),
            Pick::Choose | Pick::Add => None,
        };
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: how == Pick::Add,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            this.update(cx, |m, cx| m.picked(how, id, old, paths, cx))
                .ok();
        })
        .detach();
    }

    fn picked(
        &mut self,
        how: Pick,
        id: Option<String>,
        old: Option<PathBuf>,
        paths: Vec<PathBuf>,
        cx: &mut Context<Model>,
    ) {
        // Copied: the folder shown and fetched, the list keeps its own.
        let Some(first) = paths.first().cloned() else {
            return;
        };
        match (how, id) {
            (Pick::Choose, id) => self.choose_folder_in(id, first, cx),
            (Pick::Add, None) => {
                self.new_conversation_in(paths, cx);
            }
            (Pick::Add, Some(id)) => {
                for folder in &paths {
                    // Copied: the engine keeps one, the fetch takes another.
                    self.engine.add_folder(&id, folder.clone());
                    self.engine.git(folder.clone(), Some(Op::Fetch));
                }
                self.focus_folder_of(&id, first, cx);
            }
            (Pick::Replace, Some(id)) => {
                let Some(old) = old else {
                    return;
                };
                // Allocated: the list as it will be, in its order; the new folder copied in.
                let list = self
                    .folders_of(&id)
                    .iter()
                    .map(|f| if *f == old { first.clone() } else { f.clone() })
                    .collect();
                self.engine.set_folders(&id, list);
                // Copied: the fetch takes one, the focus keeps the other.
                self.engine.git(first.clone(), Some(Op::Fetch));
                self.focus_folder_of(&id, first, cx);
            }
            (Pick::Replace, None) => {}
        }
    }

    /// Conversation `id`'s folders, as the list has them.
    pub fn folders_of(&self, id: &str) -> &[PathBuf] {
        self.meta(id).map_or(&[], |m| m.folders.as_slice())
    }

    /// The git panel shows `folder`, when `id` is still the conversation shown.
    fn focus_folder_of(&mut self, id: &str, folder: PathBuf, cx: &mut Context<Model>) {
        if self.current.as_deref() == Some(id) {
            self.focus_folder(folder, cx);
        }
    }

    /// The conversation shown works in `folder` from now on (its first folder, the others kept
    /// beside it); the one it replaces is offered back. From the empty screen: a new
    /// conversation in it.
    pub fn choose_folder(&mut self, folder: PathBuf, cx: &mut Context<Model>) {
        // Copied: the conversation it acts on, named by what it emits.
        let id = self.current.clone();
        self.choose_folder_in(id, folder, cx);
    }

    /// `choose_folder` for conversation `id` (None: a new one, in the folder).
    fn choose_folder_in(&mut self, id: Option<String>, folder: PathBuf, cx: &mut Context<Model>) {
        let Some(id) = id else {
            // Copied: the fetch takes one, the new conversation keeps the other.
            self.engine.git(folder.clone(), Some(Op::Fetch));
            // Allocated: the new conversation's one folder.
            self.new_conversation_in(vec![folder], cx);
            return;
        };
        // Copied: the list as it was, carried by the event an Undo reads.
        let before = self.folders_of(&id).to_vec();
        if before.first() == Some(&folder) {
            return;
        }
        // Copied: the list keeps one, the fetch, the focus and the event the others.
        let after = chosen(&before, folder.clone());
        self.engine.set_folders(&id, after);
        self.engine.git(folder.clone(), Some(Op::Fetch));
        self.focus_folder_of(&id, folder.clone(), cx);
        // What left the list, offered back: the first folder it replaced (one of its own only
        // moved first: nothing left).
        if let Some(gone) = before.first().filter(|_| !before.contains(&folder)) {
            // Copied: the event carries the list to restore and what it names.
            cx.emit(Change::Unlinked {
                id,
                before: before.clone(),
                gone: gone.clone(),
                by: Some(folder),
            });
        }
    }

    /// Unties `folder` from the conversation shown at once (the folder itself is left as it
    /// is); it is offered back.
    pub fn unlink_folder(&mut self, folder: PathBuf, cx: &mut Context<Model>) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let before = self.folders();
        if !before.contains(&folder) {
            return;
        }
        self.engine.remove_folder(&id, &folder);
        cx.emit(Change::Unlinked {
            id,
            before,
            gone: folder,
            by: None,
        });
        cx.notify();
    }

    /// The folders the chip's menu offers beside the conversation's own: those of the other
    /// conversations, the most recently active first, then those a CLI last worked in.
    pub fn recent_folders(&self) -> Vec<PathBuf> {
        alpaa_engine::plus::folders::recent(&self.list, &self.folders(), &self.worked_in)
    }
}
