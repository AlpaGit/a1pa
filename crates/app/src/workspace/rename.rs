//! Renaming the conversation shown, in place of its title (F2, the palette): Enter or leaving
//! the field (a click elsewhere, Tab) keeps the name (none: a quick model gives it a title
//! again), Escape cancels, and an action on the conversation (its deletion) keeps it first.

use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{AppContext, Context, Window};

use alpaa_engine::titles::Retitled;

use super::{Page, Workspace};
use crate::strings as s;

impl Workspace {
    /// A quick model gives conversation `id` a new title: the notice says it is on its way,
    /// then the title, or why none came.
    pub(super) fn regenerate_title(&mut self, id: &str, cx: &mut Context<Self>) {
        let asked = self.model.read(cx).engine.regenerate_title(id);
        self.notify(s::title_regenerating(), None, cx);
        self._retitle = Some(cx.spawn(async move |this, cx| {
            let said = asked.await;
            let _ = this.update(cx, |this, cx| {
                // The sentence with the title in it: once, when it comes.
                let line = match said {
                    Retitled::Titled(title) => s::title_done().replace("{title}", &title),
                    Retitled::NoExchange => s::title_no_exchange().to_string(),
                    Retitled::NoModel => s::title_no_model().to_string(),
                };
                this.notify(&line, None, cx);
            });
        }));
    }

    pub(super) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let meta = {
            let m = self.model.read(cx);
            m.current.as_ref().and_then(|id| m.meta(id)).cloned()
        };
        let Some(meta) = meta else { return };
        self.page = Page::Thread;
        self.follow_pairing(cx);
        self.follow_looking(cx);
        let field = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::untitled)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Sm)
        });
        field.update(cx, |f, cx| {
            f.set_text(meta.title.clone(), cx);
            f.select_text(cx);
        });
        field.read(cx).focus(window);
        let subs = vec![cx.subscribe_in(
            &field,
            window,
            |this: &mut Workspace, _, ev: &TextAreaEvent, window, cx| match ev {
                TextAreaEvent::Submit => this.end_rename(true, window, cx),
                TextAreaEvent::Cancel => this.end_rename(false, window, cx),
                // The focus went where the user put it: the name is kept, the focus stays there.
                TextAreaEvent::Blurred => this.keep_rename(cx),
                _ => {}
            },
        )];
        self.renaming = Some((meta.id, field, subs));
        cx.notify();
    }

    /// Enter or Escape: the name is kept, or not, and the composer takes the focus back.
    fn end_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.is_none() {
            return;
        }
        if keep {
            self.keep_rename(cx);
        } else {
            self.cancel_rename(cx);
        }
        self.composer.read(cx).focus(window, cx);
    }

    /// The name typed is kept (an empty one keeps the old name), and the title is back.
    pub(super) fn keep_rename(&mut self, cx: &mut Context<Self>) {
        let Some((id, field, _)) = self.renaming.take() else {
            return;
        };
        let title = field.read(cx).text().trim().to_string();
        // Renamed to nothing: a quick model gives it a title again.
        if title.is_empty() {
            self.regenerate_title(&id, cx);
        } else {
            let m = self.model.read(cx);
            let members = m
                .family_of(&id)
                .map(|f| f.members)
                .unwrap_or_else(|| vec![id.clone()]);
            for member in members {
                m.engine.rename(&member, title.clone());
            }
        }
        cx.notify();
    }

    /// Escape: the name typed is dropped.
    pub(super) fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        if self.renaming.take().is_some() {
            cx.notify();
        }
    }
}
