//! What a turn's steps changed in its folders, under its unfolded steps: each file, how many
//! lines it gained and lost, and its changes, read from the calls logged (`alpaa_engine::
//! changes`). Nothing shows for steps that changed nothing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use alpaa_engine::activity::unfold::{changed, sign};
use alpaa_engine::changes::Mark;
use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, radius, space};
use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div};

use super::ThreadView;
use crate::strings as s;

/// The files the steps unfolded changed, by their first message, with the last message they
/// were read to; inside the view (drawn from `&self`), on its thread alone.
pub(super) type Cache = RefCell<HashMap<u64, (u64, Rc<[Shown]>)>>;

/// A file changed, ready to draw: its texts made once, when its calls are read.
pub(super) struct Shown {
    path: SharedString,
    /// The lines gained and lost, as drawn ("+3", "−1"); None for none.
    added: Option<SharedString>,
    removed: Option<SharedString>,
    lines: Vec<(Mark, SharedString)>,
    /// What says the lines left out, past the file's or the turn's share.
    more: Option<SharedString>,
}

impl ThreadView {
    /// The files the steps `first..=last` changed: read again only when a call came since.
    fn shown_changes(&self, first: u64, last: u64, cx: &Context<Self>) -> Rc<[Shown]> {
        if let Some((end, files)) = self.step_changes.borrow().get(&first)
            && *end == last
        {
            // A share of what was read, not a copy.
            return Rc::clone(files);
        }
        let files: Rc<[Shown]> = self.read_changes(first, last, cx).into();
        self.step_changes
            .borrow_mut()
            .insert(first, (last, Rc::clone(&files)));
        files
    }

    /// The files the steps changed, their texts made once (`alpaa_engine::activity::unfold`).
    fn read_changes(&self, first: u64, last: u64, cx: &Context<Self>) -> Vec<Shown> {
        let model = self.model.read(cx);
        let Some(thread) = model.thread_of(self.id.as_deref()) else {
            return Vec::new();
        };
        // The conversation's folders, borrowed: a path in one of them is shown from it.
        let folders = self
            .id
            .as_ref()
            .and_then(|id| model.meta(id))
            .map_or(&[][..], |m| &m.folders[..]);
        changed(thread.roots.range(first..=last).map(|(_, r)| r), folders)
            .into_iter()
            .map(|f| Shown {
                // The path moves in; the counts as drawn, made once.
                path: f.path.into(),
                added: (f.added > 0).then(|| format!("+{}", f.added).into()),
                removed: (f.removed > 0).then(|| format!("\u{2212}{}", f.removed).into()),
                more: (f.more > 0)
                    .then(|| s::changes_more().replace("{n}", &f.more.to_string()).into()),
                lines: f
                    .lines
                    .into_iter()
                    // Each line with its sign, made once for every frame that draws it.
                    .map(|l| (l.mark, format!("{} {}", sign(l.mark), l.text).into()))
                    .collect(),
            })
            .collect()
    }

    /// The changes of the steps `first..=last`, under their unfolded calls; None when they
    /// changed nothing.
    pub(super) fn render_changes(
        &self,
        first: u64,
        last: u64,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let files = self.shown_changes(first, last, cx);
        if files.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let color = |mark: Mark| match mark {
            Mark::Added => theme.success,
            Mark::Removed => theme.danger,
            Mark::Kept => theme.text_faint,
        };
        let file =
            |f: &Shown| {
                // Shares of the texts made when the calls were read: no copy per frame.
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .font_family(theme.font_mono.clone())
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(f.path.clone()).keep_end())
                            .children(f.added.clone().map(|added| {
                                div().flex_none().text_color(theme.success).child(added)
                            }))
                            .children(f.removed.clone().map(|removed| {
                                div().flex_none().text_color(theme.danger).child(removed)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .px(space::S3)
                            .py(space::S2)
                            .rounded(radius::SM)
                            .bg(theme.code_bg)
                            .font_family(theme.font_mono.clone())
                            .text_scale(TextSize::Xs)
                            .children(f.lines.iter().map(|(mark, text)| {
                                div()
                                    .text_color(color(*mark))
                                    .child(OneLine::new(text.clone()))
                            }))
                            .children(f.more.clone().map(|more| {
                                div().pt(space::S1).text_color(theme.text_faint).child(more)
                            })),
                    )
            };
        Some(
            div()
                .pl(space::S6)
                .pr(space::S4)
                .pt(space::S2)
                .flex()
                .flex_col()
                .gap(space::S3)
                .children(files.iter().map(file))
                .into_any_element(),
        )
    }
}
