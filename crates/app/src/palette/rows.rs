//! The palette's rows: actions and conversations, then the messages found under their title.

use alpaa_core::Kind;
use alpaa_ui::{
    ActiveTheme, ButtonSize, Icon, IconButton, IconName, IconSize, Kbd, OneLine, StyledExt,
    TextSize, radius, size, space,
};
use gpui::{
    AnyElement, Context, ElementId, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder,
};

use super::Palette;
use crate::strings as s;

/// One row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// An action or a conversation (an index in `entries`).
    Entry(usize),
    /// The title of the messages' section.
    Messages,
    /// Opened empty: the title of the actions the moment makes likely, then of all the rest.
    Suggested,
    Everything,
    /// A message found (an index in `hits`).
    Hit(usize),
    /// The index is still catching up, and nothing was found yet.
    Indexing,
}

impl Row {
    pub(super) fn height(self) -> Pixels {
        match self {
            Row::Entry(_) | Row::Indexing => size::ROW,
            Row::Messages | Row::Suggested | Row::Everything => size::CONTROL_SM,
            // Two lines: the excerpt, then its conversation's title.
            Row::Hit(_) => TextSize::Md.line_height() + TextSize::Sm.line_height() + space::S2 * 2.,
        }
    }

    pub(super) fn selectable(self) -> bool {
        matches!(self, Row::Entry(_) | Row::Hit(_))
    }
}

impl Palette {
    pub(super) fn render_row(&self, k: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.rows.get(k) {
            Some(&Row::Entry(i)) => self.render_entry(k, i, cx),
            Some(&Row::Hit(h)) => self.render_hit(k, h, cx),
            Some(&heading @ (Row::Messages | Row::Suggested | Row::Everything)) => {
                let theme = cx.theme();
                div()
                    .h(heading.height())
                    .flex()
                    .items_end()
                    .px(space::S3)
                    .pb(space::S1)
                    .text_scale(TextSize::Xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_faint)
                    .child(match heading {
                        Row::Suggested => s::palette_suggested(),
                        Row::Everything => s::palette_everything(),
                        _ => s::palette_messages(),
                    })
                    .into_any_element()
            }
            Some(&Row::Indexing) => {
                let theme = cx.theme();
                div()
                    .h(Row::Indexing.height())
                    .flex()
                    .items_center()
                    .px(space::S3)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(OneLine::new(s::palette_indexing()))
                    .into_any_element()
            }
            None => div().into_any_element(),
        }
    }

    fn render_entry(&self, k: usize, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(e) = self.entries.get(i) else {
            return div().into_any_element();
        };
        let (current, state, available) = match &e.does {
            super::entries::Does::OpenBranch(branch) => match branch.status.activity {
                Some(activity) => (branch.status.shown, activity.label(), true),
                None => (false, Some(s::branch_unavailable()), false),
            },
            _ => (false, None, true),
        };
        let selected = available && k == self.selected;
        // Owned: GPUI uses the row's id as the hover group for its trash button too.
        let id = SharedString::from(if self.offered_row(k) {
            format!("palette-offered-{i}")
        } else {
            format!("palette-{i}")
        });
        div()
            // Shared: the element and its hover group use the same string.
            .id(id.clone())
            .when(self.branch_scope, |d| d.group(id.clone()))
            .w_full()
            .flex()
            .items_center()
            .gap(space::S3)
            .h(size::ROW)
            .px(space::S3)
            .rounded(radius::MD)
            .text_scale(TextSize::Md)
            .text_color(if !available {
                theme.text_faint
            } else if selected {
                theme.text
            } else {
                theme.text_muted
            })
            .when(selected, |d| d.bg(theme.bg_active))
            .when(available, |d| {
                d.cursor_pointer().hover(|d| d.bg(theme.bg_hover))
            })
            .child(Icon::new(e.icon).size(IconSize::Sm).color(theme.text_faint))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    // A share of the label the entry keeps, not a copy.
                    .child(OneLine::new(e.label.clone())),
            )
            .when(current, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(s::branch_shown()),
                )
            })
            .when_some(state, |d, label| {
                d.child(
                    div()
                        .flex_none()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(label),
                )
            })
            // The keys the user gave the action, if any (an action a1pa gives none included),
            // else a1pa's, none if they run it no more.
            .when_some(keys_of_entry(e), |d, sc| d.child(Kbd::keystroke(&sc)))
            .when(self.branch_scope, |d| {
                // Keep the action's width even when the branch goes away while the picker is open.
                d.child(
                    div()
                        .w(size::CONTROL_SM)
                        .flex_none()
                        .when(available, |slot| {
                            slot.child(
                                IconButton::new(
                                    ("trash-branch", i),
                                    IconName::Trash,
                                    s::trash_branch(),
                                )
                                .size(ButtonSize::Sm)
                                .shortcut(crate::actions::TRASH_BRANCH_KEYS)
                                .tab_stop(false)
                                .reveal_on_hover(id)
                                .revealed(selected && alpaa_ui::focus_visible(cx))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.trash_branch(i, cx);
                                    },
                                )),
                            )
                        }),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.choose(k, cx)))
            .into_any_element()
    }

    /// A message found: its excerpt, the words found emphasized, over its conversation's title.
    fn render_hit(&self, k: usize, h: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(hit) = self.hits.get(h) else {
            return div().into_any_element();
        };
        let title = self
            .model
            .read(cx)
            .meta(&hit.conversation)
            .map(|m| m.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| s::untitled().to_string());
        let selected = k == self.selected;
        let found = HighlightStyle {
            color: Some(theme.text),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        // The snippet is the hit's: copied for the line, which outlives this borrow.
        let excerpt = OneLine::new(hit.snippet.clone())
            .highlights(hit.found.iter().map(|r| (r.clone(), found)));
        // Who wrote it, as the composer and the thread show them.
        let icon = if hit.kind == Kind::User {
            IconName::User
        } else {
            IconName::Sparkles
        };
        div()
            .id(ElementId::from((
                SharedString::from(format!("palette-hit-{}", hit.conversation)),
                hit.index as usize,
            )))
            .w_full()
            .flex()
            .items_center()
            .gap(space::S3)
            .h(Row::Hit(h).height())
            .px(space::S3)
            .rounded(radius::MD)
            .cursor_pointer()
            .when(selected, |d| d.bg(theme.bg_active))
            .hover(|d| d.bg(theme.bg_hover))
            .child(Icon::new(icon).size(IconSize::Sm).color(theme.text_faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(if selected {
                                theme.text
                            } else {
                                theme.text_muted
                            })
                            .child(excerpt),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_faint)
                            .child(OneLine::new(title)),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.choose(k, cx)))
            .into_any_element()
    }
}

/// The keys an entry shows: the user's for its action when the user gave it keys (one a1pa gives
/// none included; none when the user left it without any), else a1pa's as the user's keys leave
/// them.
fn keys_of_entry(e: &super::entries::Entry) -> Option<std::borrow::Cow<'static, str>> {
    if let super::entries::Does::Run(action) = &e.does
        && let Some(user) = alpaa_ui::keys_for(action.name())
    {
        return user.map(std::borrow::Cow::Owned);
    }
    e.shortcut.and_then(alpaa_ui::shown_keys)
}
