//! The heavy block's keyboard (`heavy`): its cursor over the rows, the line of what the system's
//! trash would not take and the head, and what a click, Enter and Delete do on a row: show it in
//! its folder, or move it to the trash at once with Undo.

use alpaa_engine::git::{Op, Probe};
use gpui::{Context, Window};

use super::GitPanel;
use crate::strings as s;

/// Where the block's keyboard cursor is; None: the head.
// Clone: the panel compares the cursor it drew with where a key moves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum HeavyCursor {
    /// A row, by its path: a look that reorders the rows keeps it on its entry.
    Row(String),
    /// The line of what the system's trash would not take.
    Kept,
}

impl GitPanel {
    /// The unfolded block asked from the palette: the cursor on its first row.
    pub fn show_heavy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.heavy_open = true;
        self.heavy_cursor = self.heavy_place(0, cx);
        window.focus(&self.heavy_focus);
        // The cursor's row in sight once the block is laid out open: two frames on, the next
        // one draws it, the one after reads where it went.
        cx.on_next_frame(window, |_, window, cx| {
            cx.on_next_frame(window, |this, _, cx| {
                this.reveal_row(&this.scrolls.heavy, 0);
                cx.notify();
            })
        });
        cx.notify();
    }

    pub(super) fn fold_heavy(&mut self, cx: &mut Context<Self>) {
        self.heavy_open = !self.heavy_open;
        self.heavy_cursor = None;
        cx.notify();
    }

    /// The cursor moved by `by` over the rows, the line of what stays kept, then the head.
    pub(super) fn step_heavy(&mut self, by: isize, cx: &mut Context<Self>) {
        let (rows, at) = {
            let m = self.model.read(cx);
            let w = m
                .repo()
                .and_then(|r| r.weighed.as_ref())
                .filter(|_| self.heavy_open);
            let rows = w.map_or(&[][..], |w| w.rows.as_slice());
            let at = match &self.heavy_cursor {
                Some(HeavyCursor::Row(p)) => rows.iter().position(|l| l.heavy.path == *p),
                Some(HeavyCursor::Kept) => Some(rows.len()),
                None => None,
            };
            (rows.len(), at)
        };
        let places = self.heavy_places(cx);
        let to = (at.unwrap_or(places) as isize + by).clamp(0, places as isize) as usize;
        self.heavy_cursor = self.heavy_place(to, cx);
        if to < rows {
            self.reveal_row(&self.scrolls.heavy, to);
        } else {
            self.reveal_foot(super::foot::FootBlock::Heavy, cx);
        }
        cx.notify();
    }

    /// The cursor's places over the head, from the top: each row, then the line of what stays
    /// kept when there is one.
    fn heavy_places(&self, cx: &Context<Self>) -> usize {
        let m = self.model.read(cx);
        m.repo()
            .and_then(|r| r.weighed.as_ref())
            .filter(|_| self.heavy_open)
            .map_or(0, |w| w.rows.len() + usize::from(w.kept > 0))
    }

    /// The cursor at place `k` from the top (`heavy_places`); past them, the head (None). Owned:
    /// the cursor keeps a row's path past the borrow of the model.
    fn heavy_place(&self, k: usize, cx: &Context<Self>) -> Option<HeavyCursor> {
        let m = self.model.read(cx);
        let w = m.repo()?.weighed.as_ref()?;
        match w.rows.get(k) {
            Some(l) => Some(HeavyCursor::Row(l.heavy.path.clone())),
            None if k == w.rows.len() && w.kept > 0 => Some(HeavyCursor::Kept),
            None => None,
        }
    }

    /// The git folder where what the system's trash would not take waits, shown.
    pub(super) fn reveal_kept(&self, cx: &mut Context<Self>) {
        let at = self
            .model
            .read(cx)
            .repo()
            .and_then(|r| r.weighed.as_ref())
            // Cloned: the folder, shown past the borrow of the model.
            .and_then(|w| w.kept_at.clone());
        if let Some(at) = at {
            cx.reveal_path(&super::file_menu::system_path(&at, ""));
        }
    }

    /// The entry at `path` (from the repository's root) shown in its folder, or moved to the
    /// trash at once: put aside in the git folder, its row gone, and the window offers Undo.
    pub(super) fn heavy_at(
        &mut self,
        path: &str,
        trash: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (folder, root) = {
            let m = self.model.read(cx);
            let root = m
                .repo()
                .and_then(|r| r.weighed.as_ref())
                .filter(|w| w.rows.iter().any(|l| l.heavy.path == path))
                .and_then(|_| match m.repo()?.probe.as_ref()? {
                    // Owned: the action acts on it past the borrow of the model.
                    Probe::Repo(s) => Some(s.root.clone()),
                    _ => None,
                });
            (m.folder(), root)
        };
        let (Some(folder), Some(root)) = (folder, root) else {
            return;
        };
        if !trash {
            cx.reveal_path(&super::file_menu::system_path(&root, path));
            return;
        }
        // A number of its own, from the clock: where it waits, and what Undo finds it by.
        let stamp = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0);
        // Owned: the action and its Undo each keep the path.
        let op = Op::SetAside {
            path: path.to_string(),
            stamp,
        };
        let undo = Op::BringBack {
            path: path.to_string(),
            stamp,
        };
        let name = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(path);
        // Allocated: the notice's words, once per press.
        let text = s::heavy_trashed().replace("{name}", name);
        self.undoing.push((folder, op.clone(), text, undo));
        let k = self.heavy_places_of(path, cx);
        // Its row goes at once: the next weighing says the same.
        self.model.update(cx, |m, cx| m.forget_heavy(path, cx));
        // The cursor takes the place the row left (the next row, or the one before it at the
        // end), else the head; with nothing left, the block goes and the focus with it moves to
        // the changed files, or the folders' switcher at the top.
        self.heavy_cursor = k
            .and_then(|k| {
                let places = self.heavy_places(cx);
                (places > 0).then(|| k.min(places - 1))
            })
            .and_then(|k| self.heavy_place(k, cx));
        let gone = self
            .model
            .read(cx)
            .repo()
            .and_then(|r| r.weighed.as_ref())
            .is_none_or(|w| w.rows.is_empty() && w.past == 0 && w.kept == 0);
        if gone && self.heavy_focus.is_focused(window) {
            let changes = self
                .model
                .read(cx)
                .repo()
                .and_then(|r| r.probe.as_ref())
                .is_some_and(|p| matches!(p, Probe::Repo(s) if !s.changes.is_empty()));
            window.focus(match changes {
                true => &self.changes_focus,
                false => &self.switcher,
            });
        }
        self.run(op, cx);
    }

    /// The place of the row at `path` among the cursor's places, while it shows.
    fn heavy_places_of(&self, path: &str, cx: &Context<Self>) -> Option<usize> {
        let m = self.model.read(cx);
        let w = m.repo()?.weighed.as_ref()?;
        w.rows.iter().position(|l| l.heavy.path == path)
    }
}
