//! The model list as drawn: its filter, the accounts or the models under their heads, what the
//! provider says of the highlighted one, and the lines and buttons under the list.

use alpaa_ui::Autoscroll;

use alpaa_engine::connect::Offering;
use alpaa_engine::picks::is_favorite;
use alpaa_ui::{ActiveTheme, Button, IconName, Popover, StyledExt, TextSize, size, space};
use gpui::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder,
};

use super::Composer;
use super::pick_list::PickEntry;
use super::pick_rows::RowState;
use crate::strings as s;

impl Composer {
    pub(super) fn render_picker(
        &self,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = self.current_pick(cx);
        // Cloned: the rows are drawn with `cx` lent to their listeners, so not borrowed from the
        // model (a few connectors, while the list is open).
        let connectors = self.model.read(cx).connectors.clone();
        let live = self.model.read(cx).engine.config();
        let now = chrono::Utc::now().timestamp_millis();
        let (entries, more) = self.pick_entries(cx);
        let found = entries.iter().any(|e| {
            matches!(
                e,
                PickEntry::Model(..) | PickEntry::Preset(_) | PickEntry::Account(_)
            )
        });
        // In an account's models, the way back to the accounts, before the filter.
        let back = self.chosen_account(cx).is_some() && connectors.len() > 1;
        let digits = alpaa_ui::shortcut_hints(cx);
        // Its children are the entries, one each: the highlight is scrolled to by its place. At
        // most half the window, and the only part that gives up room: the filter, the lines
        // under the list and the buttons always show, down to the smallest window, and the
        // field is never covered.
        let half = window.viewport_size().height * 0.5;
        let mut list = div()
            .id("picker-list")
            .flex()
            .flex_col()
            .flex_shrink()
            .min_h_0()
            .max_h(half.min(size::PALETTE_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.picker_scroll)
            .autoscroll(&self.picker_scroll);
        let mut k = 0;
        // What the providers say of the models listed: the highlighted one's, whole, under the
        // list, in a room kept while any of them says something (nothing moves as it changes).
        let mut any_about = false;
        let mut sel_about = None;
        for (row, entry) in entries.iter().enumerate() {
            match entry {
                PickEntry::Presets => list = list.child(self.render_presets_head(cx)),
                PickEntry::Preset(p) => {
                    let digit = (digits && k < 9).then_some(k + 1);
                    // Its note shows where a model's description does, under the list, for the
                    // highlight as for the pointer.
                    let note = p.when.trim();
                    any_about |= !note.is_empty();
                    if k == self.picker_sel && !note.is_empty() {
                        // Owned: drawn under the list.
                        sel_about = Some(note.to_string());
                    }
                    list = list.child(self.render_preset_row(p, k == self.picker_sel, digit, cx));
                    k += 1;
                }
                PickEntry::Account(ci) => {
                    let c = &connectors[*ci];
                    let state = super::pick_accounts::AccountState {
                        highlighted: k == self.picker_sel,
                        selected: current.as_ref().is_some_and(|p| p.connector == c.config.id),
                        digit: (digits && k < 9).then_some(k + 1),
                    };
                    list = list.child(self.render_account_row(c, state, now, &live, cx));
                    k += 1;
                }
                PickEntry::Connector(ci) => {
                    list = list.child(self.render_head(&connectors[*ci], row == 0, now, &live, cx));
                }
                PickEntry::Model(ci, pick) => {
                    let c = &connectors[*ci];
                    let o = Offering::of(c);
                    let state = RowState {
                        highlighted: k == self.picker_sel,
                        selected: current.as_ref().is_some_and(|p| {
                            p.connector == pick.connector && o.same(&p.model, &pick.model)
                        }),
                        also: self.also_has(pick, cx),
                        favorite: is_favorite(&live, &pick.connector, &pick.model),
                        digit: (digits && k < 9).then_some(k + 1),
                    };
                    let about = o.about(&pick.model);
                    any_about |= about.is_some();
                    list =
                        list.child(self.render_pick_row(c, pick, state, about.as_deref(), now, cx));
                    if k == self.picker_sel {
                        sel_about = about;
                    }
                    k += 1;
                }
            }
        }
        let mut popover = Popover::new().width(size::PICKER_WIDTH);
        if let Some(room) = self.room_over(window) {
            popover = popover.max_height(room);
        }
        let mut col = popover
            // Its text lines up with the models' names; the choice saved as a preset at its end,
            // a quiet button (and the palette).
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .pl(if back { space::S1 } else { space::S3 })
                    .pr(space::S1)
                    .py(space::S1)
                    .when(back, |d| {
                        d.child(
                            alpaa_ui::IconButton::new(
                                "picker-back",
                                IconName::ChevronLeft,
                                s::picker_accounts(),
                            )
                            .tab_stop(false)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.back_to_accounts(window, cx);
                                },
                            )),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(space::S1)
                            .child(self.picker_filter.clone()),
                    )
                    .child(
                        alpaa_ui::IconButton::new(
                            "picker-save-preset",
                            IconName::ListPlus,
                            alpaa_engine::presets::preset_save(),
                        )
                        .tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| this.save_as_preset(cx))),
                    ),
            )
            .child(list);
        if any_about {
            // Apart from the last connector's lines above it: a hairline, as a menu's sections.
            col = col
                .child(
                    div()
                        .flex_none()
                        .mt(space::S1)
                        .mx(space::S2)
                        .h(size::HAIRLINE)
                        .bg(cx.theme().border),
                )
                .child(
                    div()
                        .flex_none()
                        .h(TextSize::Xs.line_height() * 2. + space::S2)
                        .overflow_hidden()
                        .px(space::S3)
                        .pt(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(cx.theme().text_muted)
                        .children(sel_about),
                );
        }
        if !found && !self.picker_filter.read(cx).text().trim().is_empty() {
            col = col.child(picker_line(s::picker_no_match().to_string(), cx));
        }
        if more > 0 {
            let line = s::picker_more().replace("{n}", &more.to_string());
            col = col.child(picker_line(line, cx));
        }
        // What Shift does, while more than one model is listed (a preset is no model).
        if self.picks(cx).len() > 1 {
            col = col.child(picker_line(s::also_hint().to_string(), cx));
        }
        col.child(div().flex_none().h(space::S1))
            .children(self.render_smart_row(cx))
            .child(
                div().flex_none().px(space::S1).pb(space::S1).child(
                    Button::new("picker-add", s::add_connector())
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .full_width()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_model_menus(window, cx);
                            if let Some(f) = &this.on_settings {
                                f(window, cx);
                            }
                        })),
                ),
            )
    }
}

/// A quiet line under the list: nothing found, or how many more there are.
fn picker_line(text: String, cx: &App) -> Div {
    div()
        .flex_none()
        .px(space::S3)
        .py(space::S1)
        .text_scale(TextSize::Xs)
        .text_color(cx.theme().text_faint)
        .child(text)
}
