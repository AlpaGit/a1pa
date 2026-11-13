//! The messages waiting for the turn to end, above the field (AGENTS.md §3, "File"): each one can
//! come back to be edited, or go now. A row acts on its own message, by its id: once the head
//! has left, a click never lands on the neighbour, and a second click finds nothing to do.

use alpaa_ui::{
    ActiveTheme, IconButton, IconName, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{App, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window, div};

use super::Composer;
use crate::strings as s;

impl Composer {
    /// A queued message back in the field, to edit it: before what the field holds. Nothing if
    /// it already left (sent, or taken back by an earlier click).
    pub(super) fn unqueue(&mut self, q: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.draft_of.clone() else {
            return;
        };
        let engine = self.model.read(cx).engine.clone();
        let Some(out) = engine.unqueue(&id, q) else {
            return;
        };
        // An edit in progress is left as Escape leaves it (offered back): the queued text joins
        // the draft, never the edit, which would send it as a branch.
        self.leave_edit(cx);
        let text = out.text;
        // Its files come back before the draft's.
        if !out.files.is_empty() {
            self.model.update(cx, |m, cx| {
                let mut files = out.files;
                files.retain(|f| !m.files(&id).iter().any(|g| g.id == f.id));
                files.extend_from_slice(m.files(&id));
                m.set_files(&id, files, cx);
            });
        }
        let held = self.field_text(cx);
        let text = if held.trim().is_empty() {
            text
        } else {
            format!("{text}\n\n{held}")
        };
        // Its pastes and the field's fold again (`folds`).
        self.show(text, cx);
        self.save_draft(cx);
        self.focus(window, cx);
        cx.notify();
    }

    /// The id of the message queued first; None while nothing waits.
    pub(super) fn first_queued(&self, cx: &App) -> Option<u64> {
        let queue = self.model.read(cx).queue_of(self.draft_of.as_deref());
        queue.first().map(|q| q.id)
    }

    /// The id of the message queued last; None while nothing waits.
    pub(super) fn last_queued(&self, cx: &App) -> Option<u64> {
        let queue = self.model.read(cx).queue_of(self.draft_of.as_deref());
        queue.last().map(|q| q.id)
    }

    /// A queued message, now: the running call takes it between two tool calls.
    pub(super) fn send_queued(&mut self, q: u64, cx: &mut Context<Self>) {
        if let Some(id) = self.draft_of.clone() {
            self.model.read(cx).engine.send_queued(&id, q);
        }
    }

    pub(super) fn render_queue(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        // Each row's id and the start of its words, never the whole message (a queued paste
        // may be 100 KiB): the rows own them past the model's borrow, a short queue drawn while
        // one waits.
        let queue: Vec<(u64, String)> = self
            .model
            .read(cx)
            .queue_of(self.draft_of.as_deref())
            .iter()
            .map(|m| (m.id, preview(&m.text)))
            .collect();
        if queue.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let rows = queue.into_iter().map(|(q, words)| {
            div()
                .id(("queued", q))
                .flex()
                .items_center()
                .gap(space::S2)
                .h(size::ROW)
                .px(space::S4)
                .rounded(radius::MD)
                .hover(|d| d.bg(theme.bg_hover))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        // The queued words move into the line (they are this row's own copy).
                        .child(OneLine::new(words)),
                )
                .child(
                    IconButton::new(("queued-edit", q), IconName::Pencil, s::queue_edit())
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.unqueue(q, window, cx)),
                        ),
                )
                .child(
                    IconButton::new(("queued-send", q), IconName::ArrowUp, s::queue_send_now())
                        .on_click(cx.listener(move |this, _, _, cx| this.send_queued(q, cx))),
                )
        });
        Some(
            div()
                .w_full()
                .max_w(size::READING_WIDTH)
                .flex()
                .flex_col()
                .pb(space::S2)
                .children(rows)
                .into_any_element(),
        )
    }
}

/// What a queued message's row shows: its first lines, as much as a row can hold, cut on a
/// character. Allocated: the row's own words, a few hundred bytes at most.
fn preview(text: &str) -> String {
    let end = text
        .char_indices()
        .nth(PREVIEW_CHARS)
        .map_or(text.len(), |(ix, _)| ix);
    text[..end].to_string()
}

/// The characters a queued row shows at most: more than the widest row, far less than a paste.
const PREVIEW_CHARS: usize = 400;
