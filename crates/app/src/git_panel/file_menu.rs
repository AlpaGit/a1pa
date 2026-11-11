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
                // Owned: the items act on it after the list has moved on (a folder's path ends
                // in "/").
                (status.root.join(c.path.trim_end_matches('/')), c.kind)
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
