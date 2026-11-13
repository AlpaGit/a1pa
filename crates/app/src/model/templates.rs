//! The user's prompt templates (`alpaa_engine::slash::templates`) of each conversation shown,
//! read off the window's thread from the folders the conversation works in: one copy that the
//! composer's `/` list and the commands a reply offers both read, so that what a reply offers is
//! what the field runs. Read again when the list opens, when a conversation is shown, and when its
//! folders change; `Change::Templates` tells what was read.

use std::collections::HashMap;
use std::path::PathBuf;

use alpaa_engine::slash::{self, Template};
use gpui::{AppContext, Context, Task};

use super::{Change, Model};

/// The templates read for each conversation shown in this window's life (a few short files
/// each), with the folders they were read from, and the reads under way.
#[derive(Default)]
pub struct Templates {
    read: HashMap<String, (Vec<PathBuf>, Vec<Template>)>,
    reading: HashMap<String, Task<()>>,
}

impl Model {
    /// The commands of conversation `id`'s CLI, as its field runs them: what the `/` list and a
    /// reply's links offer (none while Smart-Compact is on: its turns start with the view, and
    /// the CLI would read them as words).
    pub fn slash_cli(&self, id: &str) -> slash::Cli<'_> {
        let Some(meta) = self.meta(id) else {
            return slash::Cli::NONE;
        };
        let smart = meta
            .smart
            .on
            .unwrap_or_else(|| self.engine.smart_compact_setting());
        let connector = match &meta.pick {
            Some(p) => std::borrow::Cow::Borrowed(p.connector.as_str()),
            None => match self.engine.default_connector() {
                Some(c) => std::borrow::Cow::Owned(c),
                None => return slash::Cli::NONE,
            },
        };
        let view = self.connectors.iter().find(|v| v.config.id == *connector);
        slash::Cli::of(view, smart, &meta.folders)
    }

    /// The templates last read for conversation `id` (none before the first read; "" for the
    /// empty screen, whose field reads the user's own).
    pub fn templates_of(&self, id: &str) -> &[Template] {
        self.templates
            .read
            .get(id)
            .map_or(&[][..], |(_, t)| t.as_slice())
    }

    /// Reads conversation `id`'s templates again, off this thread: `always`, whatever was read
    /// before (the list opens, where a file added since shows); else only when none were read
    /// for its folders as they are now.
    pub fn read_templates(&mut self, id: &str, always: bool, cx: &mut Context<Self>) {
        // Copied: the read runs on another thread, the folders with it.
        let folders = self.meta(id).map(|m| m.folders.clone()).unwrap_or_default();
        let fresh = self
            .templates
            .read
            .get(id)
            .is_some_and(|(read_from, _)| *read_from == folders);
        if (fresh || self.templates.reading.contains_key(id)) && !always {
            return;
        }
        // Copied: the settings file's place goes with the read (its folder holds the user's
        // own templates).
        let config = self.engine.paths().config.clone();
        // Copied: the read's answer is kept under it, past this borrow.
        let key = id.to_string();
        let read = cx.background_spawn({
            // Copied: the folders go with the read, and are kept with what it found.
            let folders = folders.clone();
            async move { slash::templates::of(&config, &folders) }
        });
        let task = cx.spawn(async move |this, cx| {
            let templates = read.await;
            this.update(cx, |m, cx| {
                m.templates.reading.remove(&key);
                let changed = m
                    .templates
                    .read
                    .get(&key)
                    .is_none_or(|(_, was)| *was != templates);
                // Owned: the id, kept as the map's key and told.
                m.templates.read.insert(key.clone(), (folders, templates));
                if changed {
                    cx.emit(Change::Templates(key));
                }
            })
            .ok();
        });
        // Owned: the id, the read's key.
        self.templates.reading.insert(id.to_string(), task);
    }
}
