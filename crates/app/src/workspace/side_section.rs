//! The list's sections (`side_rows`): a heading that folds what it holds, and says how many when
//! folded; Snoozed, Settled and Working start folded. A click, or Enter on the keyboard's
//! cursor, folds or unfolds it; the choice holds while the app runs. The search and the palette
//! find what a folded section holds as any other conversation; one opened from there unfolds it,
//! and a message written in a snoozed or settled one brings it back among the others.

use alpaa_engine::sections::Section;
use alpaa_ui::{
    ActiveTheme, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, focus::focus_ring,
    focus_visible, radius, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder,
};

use super::Workspace;
use alpaa_engine::sections::said::section_label;

/// Whether a cursor key is a family's root (a section's and a project's own have a colon).
pub(super) fn is_root(key: &str) -> bool {
    !key.contains(':')
}

impl Workspace {
    /// Folds section `section`, or unfolds it. Under the pointer, which holds the list, it opens
    /// at once all the same: the click asked for it.
    pub(super) fn toggle_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let open = self
            .side_open
            .get(&section)
            .copied()
            .unwrap_or(!section.folded_at_first());
        self.side_open.insert(section, !open);
        self.relist_now(cx);
    }

    /// The list made again now, even under the pointer (a fold the user asked for).
    pub(super) fn relist_now(&mut self, cx: &mut Context<Self>) {
        let held = std::mem::replace(&mut self.side_held, false);
        self.relist(cx);
        self.side_held = held;
        cx.notify();
    }

    /// A day heading, in the stretch by recency.
    pub(super) fn render_day(ix: usize, label: &'static str, cx: &gpui::App) -> gpui::AnyElement {
        div()
            .px(space::S2)
            .pt(if ix == 0 { space::S2 } else { space::S4 })
            .pb(space::S1)
            .child(
                div()
                    .px(space::S3)
                    .text_scale(TextSize::Xs)
                    .text_color(cx.theme().text_faint)
                    .child(label),
            )
            .into_any_element()
    }

    pub(super) fn render_section(
        &mut self,
        ix: usize,
        section: Section,
        count: usize,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let key = format!("section:{section:?}");
        let cursor = self.side_focused(window)
            && focus_visible(cx)
            && self.side_cursor.as_deref() == Some(key.as_str());
        let label = match open {
            true => section_label(section).to_string(),
            // Folded: how many it holds, after its name.
            false => format!("{} ({count})", section_label(section)),
        };
        div()
            .px(space::S2)
            .pt(if ix == 0 { space::S2 } else { space::S4 })
            .child(
                div()
                    .id(("side-section", section as usize))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .h(size::ROW)
                    .px(space::S3)
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .hover(|d| d.bg(theme.bg_hover).text_color(theme.text_muted))
                    .child(
                        Icon::new(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Sm)
                        .color(theme.text_faint),
                    )
                    .child(div().flex().flex_1().min_w_0().child(OneLine::new(label)))
                    .when(cursor, |d| d.child(focus_ring(radius::MD, cx)))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(section, cx))),
            )
            .into_any_element()
    }
}
