//! The conversation's folders: the one shown, the others a menu away, one more added, one
//! untied (with an undo), one gone replaced.

use std::path::PathBuf;

use alpaa_engine::git::{Head, Probe};
use alpaa_ui::{ActiveTheme, MenuEntry, MenuItem};
use gpui::Context;

use super::GitPanel;
use super::rows::{counts, counts_row};
use crate::model::FolderPick;
use crate::strings as s;

impl GitPanel {
    /// Shows another folder of the conversation.
    pub(crate) fn show_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.focus_folder(folder, cx));
    }

    /// Asks for folders (several at once if the user wants) and ties them to the conversation;
    /// the first one is shown. The same path as the folder chip's (`Model::pick_folders`).
    pub(crate) fn add_folders(&mut self, cx: &mut Context<Self>) {
        self.model
            .update(cx, |m, cx| m.pick_folders(FolderPick::Add, cx));
    }

    /// Replaces the folder shown (gone, or unreadable) by another, at its place in the list.
    pub(super) fn change_folder(&mut self, cx: &mut Context<Self>) {
        self.model
            .update(cx, |m, cx| m.pick_folders(FolderPick::Replace, cx));
    }

    /// Unties the folder shown from the conversation at once; the window offers to undo it
    /// (AGENTS.md §3: undo rather than confirm). The folder itself is left as it is.
    pub(super) fn remove_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.model.read(cx).folder() else {
            return;
        };
        self.model.update(cx, |m, cx| m.unlink_folder(folder, cx));
        cx.notify();
    }

    /// Each folder with its branch and what is left to do in it, then adding and untying.
    pub(super) fn folder_entries(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let m = self.model.read(cx);
        let shown = m.folder();
        let mut out: Vec<MenuEntry> = Vec::new();
        // Owned view-only choices: inspecting the main repository never changes the agent's
        // working folders. The copy remains in this same menu for the return trip.
        let mut folders = m.folders();
        if let Some(main) = m
            .current
            .as_deref()
            .and_then(|id| m.meta(id))
            .and_then(|meta| meta.in_copy())
            .map(|copy| &copy.repo)
            .filter(|main| !folders.contains(main))
        {
            folders.push(main.clone());
        }
        for folder in folders {
            let repo = m.repos.get(&folder);
            let (detail, todo) = match repo.and_then(|r| r.probe.as_ref()) {
                Some(Probe::Repo(st)) => (
                    match &st.head {
                        Head::Detached(sha) => format!("{} {sha}", s::git_detached()),
                        h => h.name().to_string(),
                    },
                    counts(st),
                ),
                Some(Probe::Missing) => (s::git_missing_short().to_string(), Vec::new()),
                Some(Probe::NotRepo) => (s::git_not_repo_short().to_string(), Vec::new()),
                Some(Probe::Error(_) | Probe::NoGit) => {
                    (s::git_error_short().to_string(), Vec::new())
                }
                None => (String::new(), Vec::new()),
            };
            let mut item = MenuItem::new(m.folder_shown_name(&folder))
                .checked(shown.as_ref() == Some(&folder));
            if !detail.is_empty() {
                item = item.detail(detail);
            }
            if !todo.is_empty() {
                item = item.trailing(move |_, cx| counts_row(&todo, cx.theme(), None));
            }
            let weak = weak.clone();
            out.push(
                item.on_select(move |_, cx| {
                    weak.update(cx, |this, cx| this.show_folder(folder.clone(), cx))
                        .ok();
                })
                .into(),
            );
        }
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        let add = weak.clone();
        out.push(
            MenuItem::new(s::git_add_folder())
                .on_select(move |_, cx| {
                    add.update(cx, |this, cx| this.add_folders(cx)).ok();
                })
                .into(),
        );
        if shown
            .as_ref()
            .is_some_and(|folder| m.folders().contains(folder))
        {
            let remove = weak.clone();
            out.push(
                MenuItem::new(s::git_remove_folder())
                    .on_select(move |_, cx| {
                        remove.update(cx, |this, cx| this.remove_folder(cx)).ok();
                    })
                    .into(),
            );
        }
        // The sync after each commit, on or off in the folder's repository.
        out.extend(self.sync_entry(cx));
        let m = self.model.read(cx);
        // Cloned: the rules' line below holds the panel too (a weak handle).
        let weak_rules = weak.clone();
        // The folders' instructions optimized, as the folder chip's menu offers it (`optimize`):
        // what the conversation shown holds, its largest file's weight beside; not in a work's
        // own conversation, whose palette puts its files back.
        if let Some(largest) = m
            .instructions()
            .filter(|i| !i.kept)
            .and_then(|i| i.files.iter().max_by_key(|f| f.bytes))
        {
            use alpaa_engine::optimize::said;
            out.push(MenuEntry::Separator);
            out.push(
                MenuItem::new(said::optimize())
                    .icon(alpaa_ui::IconName::FileText)
                    .detail(said::weight_short(largest))
                    .on_select(move |_, cx| {
                        weak.update(cx, |this, cx| {
                            this.model.update(cx, |m, cx| m.optimize(None, cx));
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        // The rules the folder shown keeps in one tool only, that its shared file does not say
        // yet: every one added at once (`tool_rules`). Copied: the line keeps the rules it adds.
        let rules: Vec<alpaa_engine::tool_rules::ToolRule> = m
            .instructions()
            .map(|i| {
                i.rules
                    .iter()
                    .filter(|r| shown.as_ref().is_none_or(|f| r.folder == *f))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !rules.is_empty() {
            use alpaa_engine::tool_rules::said;
            let label = match rules.as_slice() {
                [one] => said::add_one(one),
                _ => said::add_all(rules.len()),
            };
            let panel = weak_rules;
            out.push(
                MenuItem::new(label)
                    .icon(alpaa_ui::IconName::FileText)
                    .on_select(move |_, cx| {
                        // Copied: the menu may live past one choice.
                        let rules = rules.clone();
                        panel
                            .update(cx, |this, cx| {
                                this.model.update(cx, |m, cx| m.add_tool_rules(rules, cx));
                            })
                            .ok();
                    })
                    .into(),
            );
        }
        out
    }
}
