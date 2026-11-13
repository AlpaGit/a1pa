//! Above a child's composer, the conversation that started it (`alpaa_engine::subchats`): one
//! quiet button that names it and opens it. Nothing while the conversation is the user's own,
//! detached, or its parent is in the trash. Then, for a fresh start (`alpaa_engine::fresh`), the
//! conversation it carries on from and the one that carries it on, each a quiet button that opens
//! it; nothing for one in the trash.

use alpaa_engine::fresh::said as fresh_said;
use alpaa_engine::subchats::said;
use alpaa_ui::{Button, IconName, size, space};
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div};

use super::Composer;
use crate::model::Change;

impl Composer {
    /// "Carries on from" and "Continued in": the conversations of a fresh start on either side.
    pub(super) fn render_fresh(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        let from = model
            .list
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.carries_on.as_deref())
            .and_then(|from| model.list.iter().find(|m| m.id == from))
            .filter(|m| m.trashed.is_none());
        let next = alpaa_engine::fresh::next_of(&model.list, id);
        if from.is_none() && next.is_none() {
            return None;
        }
        // Allocated: a button's words (the title made plain) and the id it opens, once per drawing.
        let link = |key: &'static str, words: &str, m: &alpaa_engine::conversations::Meta| {
            let label = match m.title.trim() {
                "" => words.replace("{title}", fresh_said::fresh_untitled()),
                t => words.replace("{title}", &alpaa_engine::words::plain(t)),
            };
            let to = m.id.clone();
            Button::new(key, label)
                .small()
                .ghost()
                .icon(IconName::MessageSquare)
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Copied: the click may come more than once; the workspace opens it.
                    let id = to.clone();
                    this.model.update(cx, |_, cx| cx.emit(Change::Open { id }));
                }))
        };
        let row = div()
            .w_full()
            .max_w(size::READING_WIDTH)
            .flex()
            .flex_wrap()
            // On the folder chip's and the track's edge.
            .px(space::S1)
            .gap(space::S1)
            .children(from.map(|m| link("fresh-from", fresh_said::fresh_from(), m)))
            .children(next.map(|m| link("fresh-next", fresh_said::fresh_next(), m)));
        Some(row.into_any_element())
    }

    pub(super) fn render_lineage(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.read(cx);
        let id = self.draft_of.as_deref()?;
        // A child, or one of its branches: who started its family.
        let (_, by) = alpaa_engine::subchats::track::launcher(&model.list, id)?;
        // Owned: the button keeps its parent's id past the model's borrow.
        let parent = by.id.clone();
        let title = by.title.trim();
        // Allocated: the button's words, once per drawing (the title made plain).
        let label = match title {
            "" => said::subchat_started_by().replace("{title}", said::subchat_untitled()),
            t => said::subchat_started_by().replace("{title}", &alpaa_engine::words::plain(t)),
        };
        Some(
            div()
                .w_full()
                .max_w(size::READING_WIDTH)
                .flex()
                // On the folder chip's and the track's edge.
                .px(space::S1)
                .gap(space::S1)
                .group("lineage")
                .child(
                    Button::new("launched-by", label)
                        .small()
                        .ghost()
                        .icon(IconName::MessageSquare)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // Copied: the click may come more than once; the workspace opens it,
                            // its history with it.
                            let id = parent.clone();
                            this.model.update(cx, |_, cx| cx.emit(Change::Open { id }));
                        })),
                )
                // The user alone detaches it: a conversation like any other from now on.
                .child(
                    Button::new("detach", alpaa_engine::subchats::track::track_detach())
                        .small()
                        .ghost()
                        // Quieter than the line it follows: on hover and on the keyboard's focus.
                        .reveal_on_hover("lineage")
                        .on_click(cx.listener(|this, _, _, cx| {
                            // Copied: the workspace detaches it, with its notice's Undo.
                            if let Some(id) = this.draft_of.clone() {
                                this.model
                                    .update(cx, |_, cx| cx.emit(Change::Detach { id }));
                            }
                        })),
                )
                .into_any_element(),
        )
    }
}
