//! "Import conversations" (`import_pick`), above the page: opened by the list's foot and the
//! palette, one dialog at a time. Once the conversations picked are imported, one opens, several
//! show in the list; what the import made can be undone from the notice (into the trash).

use alpaa_engine::import::said as w;
use gpui::{AppContext, Context, Window};

use super::Workspace;
use super::notice::Undoable;
use crate::import_pick::{ImportPick, ImportPickEvent};

impl Workspace {
    /// Opens the dialog (or closes it, open).
    pub(super) fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create(window, cx);
        if self.close_import() {
            self.focus_page(window, cx);
            cx.notify();
            return;
        }
        // One dialog at a time.
        self.palette = None;
        self.close_side(cx);
        self.close_fresh(cx);
        self.close_export();
        self.close_cli_agent();
        // A share of the model for the dialog's own reads.
        let model = self.model.clone();
        let pick = cx.new(|cx| ImportPick::new(model, window, cx));
        let sub = cx.subscribe_in(
            &pick,
            window,
            |this: &mut Workspace, _, ev: &ImportPickEvent, window, cx| match ev {
                ImportPickEvent::Dismiss => {
                    this.close_import();
                    this.focus_page(window, cx);
                    cx.notify();
                }
                ImportPickEvent::Done { ids, created, news } => {
                    this.close_import();
                    this.imported(ids, created, *news, window, cx);
                }
            },
        );
        pick.read(cx).focus(window);
        self.import_pick = Some((pick, sub));
        cx.notify();
    }

    /// Closes the dialog; whether it was open.
    pub(super) fn close_import(&mut self) -> bool {
        self.import_pick.take().is_some()
    }

    /// The focus back where the page keeps it: the composer, a sheet open over the settings
    /// (the palette closed above it), else the page.
    pub(super) fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = match self.page {
            super::Page::Settings => self.settings.read(cx).sheet_focus(),
            _ => None,
        };
        if self.page == super::Page::Thread {
            self.composer.read(cx).focus(window, cx);
        } else if let Some(sheet) = sheet {
            window.focus(&sheet);
        } else {
            window.focus(&self.page_focus);
        }
    }

    /// The conversations picked, imported: one opens; several show in the list, the first of
    /// them open. What the import made is offered back a moment (Undo puts it in the trash);
    /// several that held nothing new say so.
    fn imported(
        &mut self,
        ids: &[String],
        created: &[String],
        news: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(first) = ids.first() else {
            return;
        };
        self.select(first, window, cx);
        if ids.len() > 1 && !self.list_open() {
            self.set_sidebar(true, window, cx);
        }
        if !created.is_empty() {
            let undo = Undoable::Import {
                // Copied: the notice keeps them for its Undo (a few ids).
                ids: created.to_vec(),
            };
            self.notify(&w::done(created.len()), Some(undo), cx);
        } else if news && ids.len() > 1 {
            self.notify(&w::done(ids.len()), None, cx);
        } else if !news && ids.len() > 1 {
            self.notify(w::done_nothing(), None, cx);
        }
        cx.notify();
    }

    /// The notice's Undo of an import: what it made goes to the trash (restorable there), and the
    /// conversation shown moves off it.
    /// A fork's Undo: the fork to the trash, the conversation it was forked from shown where it
    /// was (an undo itself: what it closes is not offered back).
    pub(super) fn trash_fork(&mut self, id: String, from: String, cx: &mut Context<Self>) {
        // A share of the engine's handle, used past the model's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        if engine.trash(&id) {
            self.model.update(cx, |m, cx| {
                m.went(std::slice::from_ref(&id), Some(&from), cx)
            });
        }
    }

    pub(super) fn trash_imported(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        // A share of the engine's handle, used past the model's borrow.
        let engine = self.model.read(cx).engine.clone();
        // The settings' last import is this one: its own undo, so they no longer offer it.
        let last = self
            .model
            .read(cx)
            .import
            .last
            .as_ref()
            .is_some_and(|o| o.created == ids);
        if last {
            engine.import_undo();
        } else {
            for id in &ids {
                engine.trash(id);
            }
        }
        let model = self.model.read(cx);
        // Copied: the branch the next row opens (`family_member`), used past the model's borrow.
        let next = model
            .families()
            .into_iter()
            .find(|f| f.members.iter().all(|m| !ids.contains(m)))
            .map(|f| model.family_member(&f).clone());
        // The panes that showed them close; the last one shows the next conversation.
        // An undo itself: what it closes is not offered back.
        self.model
            .update(cx, |m, cx| m.went(&ids, next.as_deref(), cx));
    }
}
