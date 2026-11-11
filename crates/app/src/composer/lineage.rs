//! Above a child's composer, the conversation that started it (`alpaa_engine::subchats`): one
//! quiet button that names it and opens it. Nothing while the conversation is the user's own,
//! detached, or its parent is in the trash.

use alpaa_engine::subchats::said;
use alpaa_ui::{Button, IconName, size, space};
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div};

use super::Composer;
use crate::model::Change;

impl Composer {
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
                            // Copied: the click may come more than once.
                            let parent = parent.clone();
                            this.model.update(cx, |m, cx| m.select(&parent, cx));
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
