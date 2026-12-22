//! The settings page as it is laid out: one section at a time (`setting_list::Section`), its name
//! as the page's title, its settings as rows grouped in cards (`rows`), in a column as wide as
//! the messages' and centered. In a wide window, the sections' index takes the conversation
//! list's place (`nav`); in a narrow one, the page shows the list of sections first, then the
//! section with "Back" (`index`). The palette opens a setting's section, brings its card to the
//! top, then its row into view.

use alpaa_engine::config::Config;
use alpaa_engine::setting_list::{Section, Setting, group_of, section_name};
use alpaa_ui::Autoscroll;
use alpaa_ui::focus::{FocusNext, FocusPrevious};
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px,
};

use super::{Settings, SettingsEvent, rows};
use crate::strings as s;

/// A child of the scrolled page: a card, and the settings it holds (`setting_list::held`).
pub(super) type Group = (&'static [Setting], AnyElement);

/// Whether the window is wide enough for the index to take the list's place.
pub(crate) fn wide(window: &Window) -> bool {
    window.viewport_size().width >= size::NARROW_WINDOW
}

impl Settings {
    /// The cards of the section shown, in its order, each with the settings it holds; their
    /// values read in `config`, the frame's one copy of the settings.
    fn groups(&mut self, config: &Config, window: &Window, cx: &mut Context<Self>) -> Vec<Group> {
        // Allocated: a handful of cards, once per frame.
        let mut groups: Vec<Group> = Vec::with_capacity(4);
        let mut push = |setting: Setting, card: AnyElement| groups.push((group_of(setting), card));
        match self.section {
            Section::Connectors => {
                let (cards, quiet) = self.render_connectors(window, cx);
                if let Some(cards) = cards {
                    push(Setting::Connectors, cards.into_any_element());
                }
                // The switch and model redirects need at least one configured connector.
                if !self.model.read(cx).connectors.is_empty() {
                    push(
                        Setting::AutoSwitch,
                        self.render_switch(config, cx).into_any_element(),
                    );
                    push(
                        Setting::ModelRedirects,
                        self.render_redirects(config, cx).into_any_element(),
                    );
                }
                push(Setting::Connectors, quiet.into_any_element());
            }
            Section::Models => {
                push(
                    Setting::Presets,
                    self.render_presets(config, cx).into_any_element(),
                );
                if let Some(background) = self.render_background_models(config, cx) {
                    push(Setting::CommitModel, background.into_any_element());
                }
                if let Some(hidden) = self.render_hidden(config, cx) {
                    push(Setting::HiddenModels, hidden.into_any_element());
                }
            }
            Section::Appearance => {
                push(
                    Setting::Theme,
                    self.render_appearance(config, cx).into_any_element(),
                );
                push(
                    Setting::Browser,
                    self.render_browser(config, cx).into_any_element(),
                );
            }
            Section::Conversations => {
                let card = self.render_conversations(config, cx);
                push(Setting::ListGrouping, card.into_any_element());
                push(
                    Setting::TrashSettled,
                    self.render_disk(cx).into_any_element(),
                );
            }
            Section::Schedules => {
                let card = self.render_tasks(cx);
                push(Setting::Schedules, card.into_any_element());
                let card = self.render_wakes(cx);
                push(Setting::Schedules, card.into_any_element());
            }
            Section::Dictation => {
                let card = self.render_dictation(config, cx);
                push(Setting::Dictation, card.into_any_element());
            }
            Section::Agents => {
                push(Setting::Rules, self.render_rules(cx).into_any_element());
                push(
                    Setting::DefaultMode,
                    self.render_agents(config, cx).into_any_element(),
                );
                push(
                    Setting::ReadyAgents,
                    self.render_ready(config, cx).into_any_element(),
                );
                // Shared: the editor is retained while other settings sections are shown.
                let editor = rows::block(
                    alpaa_engine::subchats::limits::said::settings(),
                    None,
                    self.subagents.clone(),
                    cx,
                );
                push(
                    Setting::Subagents,
                    self.tagged(Setting::Subagents, editor).into_any_element(),
                );
                push(
                    Setting::OutsideAgents,
                    self.render_outside(cx).into_any_element(),
                );
                push(Setting::McpServers, self.render_mcp(cx).into_any_element());
            }
            Section::Skills => {
                push(Setting::Skills, self.render_skills(cx).into_any_element());
            }
            Section::Memory => {
                // Allocated once per frame for the card's two rows.
                let rows = vec![
                    self.tagged(Setting::ResumeTurns, self.render_resume(config, cx))
                        .into_any_element(),
                    self.tagged(Setting::LongCache, self.render_long_cache(cx))
                        .into_any_element(),
                ];
                push(
                    Setting::ResumeTurns,
                    rows::card(None, rows, cx).into_any_element(),
                );
            }
            Section::Phone => {
                push(Setting::Phone, self.render_phone(cx).into_any_element());
            }
            Section::Import => {
                push(Setting::Import, self.render_import(cx).into_any_element());
            }
            Section::Keys => {
                push(Setting::Keys, self.render_shortcuts(cx).into_any_element());
            }
            Section::About => {
                push(Setting::About, self.render_about(cx).into_any_element());
            }
        }
        groups
    }

    /// The row of `setting`, measured while the palette brings it into view: a card taller
    /// than the page keeps its lower rows under the fold once its top shows.
    pub(super) fn tagged(&self, setting: Setting, row: Div) -> Div {
        match self.reveal_target == Some(setting) {
            true => rows::measured(row, &self.open_bounds).track_focus(&self.reveal_focus),
            false => row,
        }
    }

    /// The page's header: the section's name in large; narrow, "Back" before it, to the list of
    /// the sections.
    fn render_header(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        // Copied: the one color it needs (`Hsla` is `Copy`).
        let text = cx.theme().text;
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(space::S2)
            .when(!wide, |d| {
                d.child(
                    IconButton::new("settings-back", IconName::ChevronLeft, s::settings_back())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.list_sections(window, cx)),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .text_scale(TextSize::Xl)
                    .text_color(text)
                    .child(section_name(self.section)),
            )
            .into_any_element()
    }

    /// The settings' instructions to every agent, in their own card: a field as wide as it.
    fn render_rules(&self, cx: &mut Context<Self>) -> gpui::Div {
        // A handle on the field (a count), drawn where it is placed.
        let field = rows::field(self.rules.clone(), cx);
        rows::card(
            None,
            // Allocated: the card's one row, once per frame.
            vec![
                rows::block(s::instructions(), Some(s::instructions_hint()), field, cx)
                    .into_any_element(),
            ],
            cx,
        )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = wide(window);
        if !wide && self.listing {
            return self.render_section_list(window, cx).into_any_element();
        }
        // The column's width on this frame, for the rows' texts that wrap (`rows::sized`): the
        // page as it was last drawn (beside the index, and the git panel when it shows), else
        // the window less the index; less its margins, at most the reading width. A width that
        // changed is drawn again at once, measured.
        let drawn = self.scroll.bounds().size.width;
        let page = match drawn > px(0.) {
            true => drawn,
            false => window.viewport_size().width - if wide { size::SIDEBAR } else { px(0.) },
        };
        let column = (page - space::S6 * 2.).min(size::READING_WIDTH);
        if column != rows::column() {
            window.request_animation_frame();
        }
        rows::set_column(column);
        // Copied once per frame: the settings as the engine holds them (it lends no borrow
        // across its lock), read by every card and the dictation's sheet.
        let config = self.model.read(cx).engine.config();
        let groups = self.groups(&config, window, cx);

        // A setting the palette asked for: its card brought to the top for a few frames (the
        // cards above it settle over the first ones, fields and gauges measured), then its row
        // into view as little as it takes (`tagged`). The header is child 0.
        if let Some((setting, frames)) = self.revealing_setting.take() {
            match groups.iter().position(|(held, _)| held.contains(&setting)) {
                // The first card under the section's title: the page from its top.
                Some(0) => self.scroll.set_offset(point(px(0.), px(0.))),
                // Its top the page's gap under the page's top, never cut by its edge (the cards'
                // bounds of the last frame, laid out before the scroll).
                Some(ix) => match self.scroll.bounds_for_item(ix + 1) {
                    Some(card) => {
                        let y = self.scroll.bounds().top() - card.top() + space::S6;
                        self.set_page_offset(y);
                    }
                    None => self.scroll.scroll_to_top_of_item(ix + 1),
                },
                None => {}
            }
            match frames > 1 {
                true => self.revealing_setting = Some((setting, frames - 1)),
                false => self.revealing_row = super::ROW_FRAMES,
            }
            window.request_animation_frame();
        } else {
            self.reveal_open_row(window);
        }
        let header = self.render_header(wide, cx);
        let children = std::iter::once(header).chain(groups.into_iter().map(|(_, g)| g));
        let sheet = self.render_dictation_sheet(&config, window, cx);
        let page = div()
            .id("settings")
            .track_focus(&self.page_focus)
            // Tab and Shift+Tab from the page after the palette brought a setting into view: on
            // from its row (the page's own place in the tab order is above the section's top).
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                if !this.tab_from_revealed(window, true) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                if !this.tab_from_revealed(window, false) {
                    cx.propagate();
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .autoscroll(&self.scroll)
            .scrollbar("settings-page-bar", &self.scroll)
            .flex()
            .flex_col()
            .gap(space::S6)
            .px(space::S6)
            .py(space::S8)
            .children(children.map(|child| {
                // Each child stretches to the page; in it, a definite width (the reading
                // column, shrunk to fit a narrow window): what is laid out in shares of it, a
                // gauge's fill first, or wraps, has a width to take its share of.
                div().flex_none().flex().justify_center().child(
                    div()
                        .w(size::READING_WIDTH)
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(child),
                )
            }));
        // The sheet of dictation's models, above the page while it is open.
        div()
            .relative()
            .size_full()
            .child(page)
            .children(sheet)
            .into_any_element()
    }
}

impl Settings {
    /// The row just opened brought into view, as little as it takes: its bottom when it ends
    /// below the fold, its top when it starts above it (a row taller than the page shows its
    /// top). Its bounds are those of the last frame drawn.
    fn reveal_open_row(&mut self, window: &mut Window) {
        if self.revealing_row == 0 {
            return;
        }
        if let Some(row) = self.open_bounds.get() {
            let view = self.scroll.bounds();
            let offset = self.scroll.offset();
            let shift = if row.top() < view.top() {
                row.top() - view.top()
            } else if row.bottom() > view.bottom() {
                let down = row.bottom() - view.bottom();
                let to_top = row.top() - view.top();
                if down < to_top { down } else { to_top }
            } else {
                px(0.)
            };
            if shift != px(0.) {
                self.set_page_offset(offset.y - shift);
            }
        }
        self.revealing_row -= 1;
        if self.revealing_row > 0 {
            window.request_animation_frame();
        }
    }

    /// Tab (`next`) or Shift+Tab from the page itself while a setting the palette brought into
    /// view was drawn: the focus goes to the tab stop after its row's start, or before it; whether
    /// it did. Once only: the row's own controls take it from there.
    fn tab_from_revealed(&mut self, window: &mut Window, next: bool) -> bool {
        // Drawn: its row measured since the palette asked (`tagged`).
        let drawn = self.reveal_target.is_some() && self.open_bounds.get().is_some();
        if !drawn || !self.page_focus.is_focused(window) {
            return false;
        }
        window.focus(&self.reveal_focus);
        match next {
            true => window.focus_next(),
            false => window.focus_prev(),
        }
        self.reveal_target = None;
        true
    }

    /// The page scrolled to `y` (0 at its top, more negative further down), within its bounds.
    fn set_page_offset(&self, y: Pixels) {
        let max = self.scroll.max_offset().height;
        let y = if y < -max {
            -max
        } else if y > px(0.) {
            px(0.)
        } else {
            y
        };
        self.scroll.set_offset(point(px(0.), y));
    }

    /// Section `section` shown, from its top (the index, the palette); narrow, in the list's
    /// place. The dictation's sheet closes with the section it opened from.
    pub(super) fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section != section {
            self.scroll.set_offset(point(px(0.), px(0.)));
            // Read again when it shows next (the language may have changed), and no longer
            // listening for keys.
            self.shortcuts = Default::default();
            self.redirect_draft.reset();
        }
        // A row being brought into view belongs to the section it was in.
        self.reveal_target = None;
        self.revealing_row = 0;
        self.section = section;
        self.listing = false;
        if section == Section::Conversations {
            self.measure_disk(cx);
        }
        // Closed with its section: where the keys were before it no longer shows either.
        self.dictation.sheet = false;
        self.dictation.back = None;
        self.index.point_at(section);
        cx.notify();
    }

    /// `show_section` from the index: narrow, the keys go to the page shown in its place (the
    /// index is no longer drawn).
    pub(super) fn open_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_section(section, cx);
        if !wide(window) {
            window.focus(&self.page_focus);
        }
    }

    /// Narrow: the list of the sections again, the focus on it.
    fn list_sections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.listing = true;
        // The section is no longer shown: no key goes to it.
        self.shortcuts = Default::default();
        window.focus(&self.index.focus);
        cx.notify();
    }

    /// The close of the page, from its index's "Back".
    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }
}
