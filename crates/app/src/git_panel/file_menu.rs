//! A changed file's context menu, on a right click on its row (Shift+F10 and the Menu key on the
//! list's cursor: `file_keys`): open it with the system's app, show it in its folder, copy its
//! path.

use std::path::PathBuf;

use alpaa_engine::git::{ChangeKind, Probe};
use alpaa_ui::{IconName, MenuEntry, MenuItem, PointerMenu};
use gpui::{ClipboardItem, Context, Pixels, Point, Window};

use super::GitPanel;
use crate::strings as s;

/// An item of a changed file's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FileAction {
    Open,
    Reveal,
    CopyPath,
}

/// The items of a changed file's menu, each with whether it can run: a deleted file has nothing
/// to open (its folder still shows).
pub(super) fn file_actions(kind: ChangeKind) -> Vec<(FileAction, bool)> {
    let there = kind != ChangeKind::Deleted;
    // Built once per opening: three items.
    vec![
        (FileAction::Open, there),
        (FileAction::Reveal, true),
        (FileAction::CopyPath, true),
    ]
}

impl GitPanel {
    /// The `k`-th changed file of the folder shown: its full path, and how it changed.
    pub(super) fn change_file(&self, k: usize, cx: &gpui::App) -> Option<(PathBuf, ChangeKind)> {
        match self.model.read(cx).repo().and_then(|r| r.probe.as_ref()) {
            Some(Probe::Repo(status)) => status.changes.get(k).map(|c| {
                // Owned: the items act on it after the list has moved on.
                (system_path(&status.root, &c.path), c.kind)
            }),
            _ => None,
        }
    }

    /// Opens the menu of the `k`-th changed file of the folder shown: where the pointer is (`at`,
    /// a right click), else under its row (Shift+F10, the Menu key); the cursor goes on it.
    pub(super) fn open_file_menu(
        &mut self,
        k: usize,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((full, kind)) = self.change_file(k, cx) else {
            return;
        };
        self.set_change_cursor(k, cx);
        if let Some(open) = self.file_menu.take() {
            open.close(window, cx);
        }
        // The menu owns its items.
        let entries: Vec<MenuEntry> = file_actions(kind)
            .into_iter()
            .map(|(action, can)| {
                // Cloned: each item's handler owns the path it acts on.
                let full = full.clone();
                let (label, icon) = match action {
                    FileAction::Open => (s::menu_file_open(), IconName::ExternalLink),
                    FileAction::Reveal => (s::menu_file_reveal(), IconName::FolderOpen),
                    FileAction::CopyPath => (s::menu_file_copy_path(), IconName::Copy),
                };
                MenuItem::new(label)
                    .icon(icon)
                    .disabled(!can)
                    .on_select(move |_, cx| match action {
                        FileAction::Open => cx.open_with_system(&full),
                        FileAction::Reveal => cx.reveal_path(&full),
                        // Allocated: the clipboard owns the path's text.
                        FileAction::CopyPath => cx.write_to_clipboard(ClipboardItem::new_string(
                            full.display().to_string(),
                        )),
                    })
                    .into()
            })
            .collect();
        // The file in each editor installed, at the first line it changes (its project's editor
        // first); nothing to open for a deleted one.
        let mut entries = entries;
        if kind != ChangeKind::Deleted {
            let model = self.model.read(cx);
            let root = match model.repo().and_then(|r| r.probe.as_ref()) {
                // Owned: the items' handlers act on it later.
                Some(Probe::Repo(status)) => Some(status.root.clone()),
                _ => None,
            };
            // The project that keeps the choice, past the model's borrow.
            let key = model.project_key();
            for (k, editor) in model
                .editors_for(key.as_deref(), true)
                .into_iter()
                .enumerate()
            {
                // Owned by the item's handler: the file, its repository, the project and a
                // handle back to the model.
                let (full, root, key, m) = (
                    full.clone(),
                    root.clone(),
                    key.clone(),
                    self.model.downgrade(),
                );
                entries.insert(
                    1 + k,
                    MenuItem::new(s::open_in().replace("{name}", editor.name))
                        .icon(IconName::ExternalLink)
                        .on_select(move |_, cx| {
                            m.update(cx, |m, cx| {
                                // Cloned: the opening owns them; the menu may be opened again.
                                m.open_in_editor(
                                    editor,
                                    full.clone(),
                                    root.clone(),
                                    key.clone(),
                                    cx,
                                )
                            })
                            .ok();
                        })
                        .into(),
                );
            }
        }
        self.file_menu = Some(PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this, window, cx| {
                if let Some(menu) = this.file_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }
}

/// `rel` (git's, with `/`; a folder's ends with one) from `root`, whole in the system's
/// separators: the shell of Windows does not read `/` in a path it shows, and git writes its
/// root with `/` too. Built once per use.
pub(super) fn system_path(root: &std::path::Path, rel: &str) -> PathBuf {
    let rel = rel.trim_end_matches('/');
    // Owned: the path shown, once per use (`root` alone when `rel` is empty).
    let joined = match rel.is_empty() {
        true => root.to_path_buf(),
        false => root.join(rel),
    };
    match cfg!(windows) {
        // Owned: the path written again with `\`.
        true => PathBuf::from(joined.to_string_lossy().replace('/', "\\")),
        false => joined,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every changed file can be shown in its folder and have its path copied; only one that
    /// is still there opens.
    #[test]
    fn a_deleted_file_does_not_open() {
        use FileAction::*;
        assert_eq!(
            file_actions(ChangeKind::Modified),
            vec![(Open, true), (Reveal, true), (CopyPath, true)]
        );
        assert_eq!(
            file_actions(ChangeKind::Deleted),
            vec![(Open, false), (Reveal, true), (CopyPath, true)]
        );
    }
}
