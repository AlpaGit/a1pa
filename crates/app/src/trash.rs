//! The trash: conversations deleted, ready to come back (AGENTS.md §3: nothing is irreversible,
//! a deleted conversation goes to a trash it can be restored from).

use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Autoscroll, Button, ButtonVariant, OneLine, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder,
};

use crate::family::Family;
use crate::model::{Change, Model};
use crate::strings as s;

pub enum TrashEvent {
    /// A conversation came back: it is shown.
    Restored(String),
}

pub struct TrashView {
    model: Entity<Model>,
    /// The page's scroll, for the middle button's autoscroll.
    /// Allocated once with the view (an `Rc` the area and autoscroll share): one made at each
    /// drawing would be another each frame.
    scroll: ScrollHandle,
    /// Conversations the trash was emptied of, whose notice still offers Undo: shown no more,
    /// deleted for good once it goes unused (`Undoable::EmptyTrash`).
    hidden: std::collections::HashSet<String>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<TrashEvent> for TrashView {}

impl TrashView {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let subs = vec![cx.subscribe(&model, |_, _, ch: &Change, cx| {
            if matches!(ch, Change::List) {
                cx.notify();
            }
        })];
        TrashView {
            model,
            scroll: ScrollHandle::new(),
            hidden: std::collections::HashSet::new(),
            _subs: subs,
        }
    }

    /// The page opens: at its top.
    pub fn opened(&self) {
        self.scroll.set_offset(gpui::Point::default());
    }

    /// Conversations `ids` shown no more: the trash was emptied of them.
    pub fn hide(&mut self, ids: &[String], cx: &mut Context<Self>) {
        // Owned: the ids outlive the notice that holds them.
        self.hidden.extend(ids.iter().cloned());
        cx.notify();
    }

    /// Conversations `ids` shown again: the emptying was undone.
    pub fn show_again(&mut self, ids: &[String], cx: &mut Context<Self>) {
        for id in ids {
            self.hidden.remove(id);
        }
        cx.notify();
    }

    /// Whether conversation `id` is shown no more (its emptying waits for its notice).
    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.contains(id)
    }

    /// The trashed conversations by family, most recently deleted first.
    fn trashed(&self, cx: &Context<Self>) -> Vec<Family> {
        let model = self.model.read(cx);
        // A child sits under its parent here only when they went to the trash at the same
        // instant (and come back together); one trashed on its own before is listed by itself.
        // Borrowed: when each conversation went to the trash, indexed once per drawing.
        let trashed_at: std::collections::HashMap<&str, Option<i64>> = model
            .list
            .iter()
            .map(|m| (m.id.as_str(), m.trashed))
            .collect();
        let with_parent = |m: &alpaa_engine::conversations::Meta| {
            m.launched_by
                .as_deref()
                .and_then(|p| trashed_at.get(p))
                .is_some_and(|t| *t == m.trashed)
        };
        let list: Vec<_> = model
            .list
            .iter()
            .filter(|m| m.trashed.is_some() && !self.hidden.contains(&m.id))
            .map(|m| {
                // Copied: the families are made from metas set as if out of the trash.
                let mut m = m.clone();
                if !with_parent(&m) {
                    m.launched_by = None;
                }
                // A family is listed whole: its members are trashed together.
                m.trashed = None;
                m
            })
            .collect();
        let mut families = crate::family::families(&list);
        let when = |f: &Family| {
            self.model
                .read(cx)
                .meta(&f.latest.id)
                .and_then(|m| m.trashed)
                .unwrap_or(0)
        };
        families.sort_by_key(|f| std::cmp::Reverse(when(f)));
        families
    }

    fn restore(&mut self, family: &Family, cx: &mut Context<Self>) {
        let engine = self.model.read(cx).engine.clone();
        for id in &family.members {
            engine.restore(id);
        }
        cx.emit(TrashEvent::Restored(family.latest.id.clone()));
    }
}

impl Render for TrashView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let families = self.trashed(cx);
        div()
            .id("trash")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .autoscroll(&self.scroll)
            .scrollbar("trash-bar", &self.scroll)
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .px(space::S6)
                    .py(space::S8)
                    .child(
                        div()
                            .w_full()
                            .max_w(size::PAGE_NARROW)
                            .flex()
                            .flex_col()
                            .gap(space::S2)
                            .child(
                                div()
                                    .pb(space::S4)
                                    .flex()
                                    .items_start()
                                    .gap(space::S4)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(space::S1)
                                            .child(
                                                div()
                                                    .text_scale(TextSize::Xl)
                                                    .text_color(theme.text)
                                                    .child(s::trash()),
                                            )
                                            .when(!families.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .text_scale(TextSize::Sm)
                                                        .text_color(theme.text_muted)
                                                        .child(s::trash_keeps()),
                                                )
                                            }),
                                    )
                                    .when(!families.is_empty(), |d| {
                                        d.child(
                                            Button::new("empty-trash", s::empty_trash())
                                                .variant(ButtonVariant::Secondary)
                                                .small()
                                                .on_click(|_, window, cx| {
                                                    window.dispatch_action(
                                                        Box::new(crate::actions::EmptyTrash),
                                                        cx,
                                                    )
                                                }),
                                        )
                                    }),
                            )
                            .when(families.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_scale(TextSize::Md)
                                        .text_color(theme.text_muted)
                                        .child(s::trash_empty()),
                                )
                            })
                            .children(families.into_iter().map(|f| {
                                let title = if f.latest.title.is_empty() {
                                    s::untitled().to_string()
                                } else {
                                    f.latest.title.clone()
                                };
                                let root = f.root.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(space::S3)
                                    .px(space::S4)
                                    .py(space::S2)
                                    .rounded(radius::MD)
                                    .bg(theme.bg_surface)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_1()
                                            .min_w_0()
                                            .text_scale(TextSize::Md)
                                            .text_color(theme.text)
                                            .child(OneLine::new(title)),
                                    )
                                    .child(
                                        Button::new(
                                            SharedString::from(format!("restore-{root}")),
                                            s::restore(),
                                        )
                                        .variant(ButtonVariant::Secondary)
                                        .small()
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| this.restore(&f, cx)),
                                        ),
                                    )
                            })),
                    ),
            )
    }
}
