//! The panel's texts written in place: an item's title, what it is and when it is done, and the
//! list's title or rules, each kept with Undo back to what it was.

use alpaa_engine::worklists::Edit;
use alpaa_ui::{TextArea, TextAreaEvent, TextSize};
use gpui::{AppContext, Context, Entity, Window};

use super::{Editing, Field, WorklistPanel};

impl WorklistPanel {
    /// Item `n`'s texts being written, in place of its row.
    pub(super) fn edit_item(&mut self, n: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.item(n, cx) else {
            return;
        };
        // Enter keeps the title (one line); in the others Ctrl+Enter keeps the texts; Escape
        // leaves them as they were.
        let field = |text: String,
                     hint: fn() -> &'static str,
                     lines: usize,
                     enter: bool,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            let f = cx.new(|cx| {
                let mut t = TextArea::new(window, cx)
                    .placeholder_fn(hint)
                    .min_lines(1)
                    .max_lines(lines)
                    .submit_on_enter(enter)
                    .text_size(TextSize::Sm);
                t.set_text(text, cx);
                t
            });
            let sub = cx.subscribe_in(&f, window, |this: &mut Self, _, ev, window, cx| match ev {
                TextAreaEvent::Submit => this.save_edit(window, cx),
                TextAreaEvent::Cancel => this.cancel_edit(window, cx),
                _ => {}
            });
            (f, sub)
        };
        let said = alpaa_engine::worklists::said::title_hint;
        let (title, a) = field(item.title, said, 2, true, window, cx);
        let said = alpaa_engine::worklists::said::what_hint;
        let (what, b) = field(item.what, said, 8, false, window, cx);
        let said = alpaa_engine::worklists::said::done_when_hint;
        let (done_when, c) = field(item.done_when, said, 4, false, window, cx);
        title.read(cx).focus(window);
        self.unfolded = Some(n);
        self.editing = Some(Editing {
            item: n,
            title,
            what,
            done_when,
            // Kept with the fields: they go together.
            _subs: vec![a, b, c],
        });
        cx.notify();
    }

    /// The texts written for the item being edited, kept (with Undo back to its own).
    pub(super) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.editing.take() else {
            return;
        };
        let text = |t: &Entity<TextArea>, cx: &Context<Self>| t.read(cx).text().trim().to_string();
        let (title, what, done_when) = (
            text(&e.title, cx),
            text(&e.what, cx),
            text(&e.done_when, cx),
        );
        window.focus(&self.items_focus);
        let Some(was) = self.item(e.item, cx) else {
            return;
        };
        // A title left empty keeps its own: the other texts written are kept all the same.
        let title = if title.is_empty() {
            // Copied: the edit keeps it, the undo keeps what it was.
            was.title.clone()
        } else {
            title
        };
        if title == was.title && what == was.what && done_when == was.done_when {
            cx.notify();
            return;
        }
        let back = vec![Edit::Texts {
            item: e.item,
            title: was.title,
            what: was.what,
            done_when: was.done_when,
        }];
        self.change(
            Edit::Texts {
                item: e.item,
                title,
                what,
                done_when,
            },
            alpaa_engine::worklists::said::changed(),
            back,
            cx,
        );
        cx.notify();
    }

    pub(super) fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            window.focus(&self.items_focus);
            cx.notify();
        }
    }

    /// The list's title or rules as a field in place.
    pub(super) fn edit_field(&mut self, which: Field, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.list(cx) else {
            return;
        };
        // Owned: the field keeps what it starts with.
        let (text, hint, lines): (String, fn() -> &'static str, usize) = match which {
            Field::Title => (
                list.title.clone(),
                alpaa_engine::worklists::said::untitled,
                1,
            ),
            Field::Rules => (
                list.rules.clone(),
                alpaa_engine::worklists::said::rules_hint,
                6,
            ),
        };
        let field = cx.new(|cx| {
            let mut t = TextArea::new(window, cx)
                .placeholder_fn(hint)
                .min_lines(lines.min(3))
                .max_lines(lines)
                .submit_on_enter(which == Field::Title)
                .text_size(TextSize::Sm);
            t.set_text(text, cx);
            t.select_text(cx);
            t
        });
        field.read(cx).focus(window);
        let sub = cx.subscribe_in(
            &field,
            window,
            |this: &mut Self, _, ev, window, cx| match ev {
                TextAreaEvent::Submit => this.save_field(window, cx),
                TextAreaEvent::Cancel => {
                    this.field = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        // In place of the last field's: one field at a time.
        self.field_sub = Some(sub);
        self.field = Some((which, field));
        cx.notify();
    }

    /// The title or rules written, kept (with Undo back to what they were).
    pub(super) fn save_field(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some((which, field)) = self.field.take() else {
            return;
        };
        let text = field.read(cx).text().trim().to_string();
        let Some(list) = self.list(cx) else {
            return;
        };
        // Owned: the undo keeps what it was.
        let (edit, back, said) = match which {
            Field::Title if !text.is_empty() && text != list.title => (
                Edit::Title(text),
                Edit::Title(list.title.clone()),
                alpaa_engine::worklists::said::renamed(),
            ),
            Field::Rules if text != list.rules => (
                Edit::Rules(text),
                Edit::Rules(list.rules.clone()),
                alpaa_engine::worklists::said::rules_changed(),
            ),
            _ => {
                cx.notify();
                return;
            }
        };
        self.change(edit, said, vec![back], cx);
        cx.notify();
    }
}
