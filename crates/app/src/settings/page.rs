//! The settings page as it is laid out: its sections grouped by subject (`setting_list::Section`),
//! each section's title and each of its settings a child of the scrolled element of its own (the
//! palette brings any setting to the top, the index any section; text nested in a column of its
//! own measured wrong and left a gap), and the index beside them, or a menu at the top of a
//! narrow page.

use alpaa_engine::setting_list::{Section, Setting, section_name, section_of};
use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, radius, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px,
};

use super::{Settings, SettingsEvent};
use crate::strings as s;

/// A child of the scrolled page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Block {
    Header,
    Title(Section),
    Setting(Setting),
}

/// The narrowest page that holds the index beside the sections: the index, its gap, the
/// sections, and the page's margins.
fn wide_from() -> Pixels {
    size::PAGE_INDEX + space::S8 + size::PAGE_NARROW + space::S6 * 2.
}

impl Settings {
    /// Whether the page has the room for the index beside it: its width as last laid out, or,
    /// before its first frame, the window's less the conversation list it likely shows.
    fn wide(&self, window: &Window) -> bool {
        let width = self.scroll.bounds().size.width;
        let width = if width > Pixels::ZERO {
            width
        } else {
            let w = window.viewport_size().width;
            if w >= size::NARROW_WINDOW {
                w - size::SIDEBAR
            } else {
                w
            }
        };
        width >= wide_from()
    }

    /// Every child of the page, in its order: the header, then each section's title before its
    /// first setting; a section with nothing to show has no title.
    fn blocks(
        &mut self,
        wide: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<(Block, AnyElement)> {
        let theme = cx.theme().clone();
        let rules = Self::section(s::instructions(), cx).child(
            div()
                .px(space::S4)
                .py(space::S3)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(self.rules.clone()),
        );
        let mut settings: Vec<(Setting, AnyElement)> = Vec::with_capacity(22);
        settings.push((
            Setting::Connectors,
            self.render_connectors(window, cx).into_any_element(),
        ));
        settings.push((Setting::Presets, self.render_presets(cx).into_any_element()));
        if let Some(hidden) = self.render_hidden(cx) {
            settings.push((Setting::HiddenModels, hidden.into_any_element()));
        }
        if let Some(commit) = self.render_commit_model(cx) {
            settings.push((Setting::CommitModel, commit.into_any_element()));
        }
        if let Some(judge) = self.render_goal_judge(cx) {
            settings.push((Setting::GoalJudge, judge.into_any_element()));
        }
        if let Some(review) = self.render_review_model(cx) {
            settings.push((Setting::ReviewModel, review.into_any_element()));
        }
        settings.push((
            Setting::AutoSwitch,
            self.render_switch(cx).into_any_element(),
        ));
        let [
            theme_choice,
            signature,
            text_size,
            language,
            grouping,
            inactive,
        ] = self.render_appearance(cx);
        settings.extend([
            (Setting::Theme, theme_choice.into_any_element()),
            (Setting::Signature, signature.into_any_element()),
            (Setting::TextSize, text_size.into_any_element()),
            (
                Setting::ThreadView,
                self.render_thread_view(cx).into_any_element(),
            ),
            (Setting::Language, language.into_any_element()),
            (Setting::ListGrouping, grouping.into_any_element()),
            (Setting::PutAway, inactive.into_any_element()),
            (
                Setting::Notifications,
                self.render_notifications(cx).into_any_element(),
            ),
            (
                Setting::Schedules,
                self.render_tasks(window, cx).into_any_element(),
            ),
            (
                Setting::Dictation,
                self.render_dictation(cx).into_any_element(),
            ),
            (Setting::Rules, rules.into_any_element()),
            (
                Setting::DefaultMode,
                self.render_mode(cx).into_any_element(),
            ),
        ]);
        if let Some(shell) = self.render_shell(cx) {
            settings.push((Setting::AgentShell, shell.into_any_element()));
        }
        settings.push((Setting::Review, self.render_review(cx).into_any_element()));
        settings.push((
            Setting::AutoAnswers,
            self.render_auto_answers(cx).into_any_element(),
        ));
        settings.push((
            Setting::OutsideAgents,
            self.render_outside(cx).into_any_element(),
        ));
        settings.push((Setting::Skills, self.render_skills(cx).into_any_element()));
        settings.extend([
            (
                Setting::SmartCompact,
                self.render_smart(cx).into_any_element(),
            ),
            (
                Setting::ResumeTurns,
                self.render_resume(cx).into_any_element(),
            ),
            (Setting::Phone, self.render_phone(cx).into_any_element()),
            (Setting::Import, self.render_import(cx).into_any_element()),
        ]);
        let mut blocks = Vec::with_capacity(settings.len() + 12);
        blocks.push((Block::Header, self.render_header(wide, window, cx)));
        let mut last = None;
        for (setting, element) in settings {
            let section = section_of(setting);
            if last != Some(section) {
                last = Some(section);
                let first = blocks.len() == 1;
                blocks.push((Block::Title(section), Self::title(section, first, cx)));
            }
            blocks.push((Block::Setting(setting), element));
        }
        blocks
    }

    /// The page's header: its title, the index's menu on a narrow page, and its close button.
    fn render_header(&self, wide: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let active = self
            .index
            .shown
            .get(self.index_active_ix())
            .map(|(section, _)| *section);
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .text_scale(TextSize::Xl)
                    .text_color(theme.text)
                    .child(s::settings()),
            )
            .when(!wide, |d| {
                d.child(self.render_index_menu(active, window, cx))
            })
            .child(
                IconButton::new("close-settings", IconName::X, s::close())
                    .shortcut("escape")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Close))),
            )
            .into_any_element()
    }

    /// The section in view, as the last frame left it (the header is drawn before the spy
    /// reads the page anew).
    fn index_active_ix(&self) -> usize {
        self.active_section
            .and_then(|a| self.index.shown.iter().position(|(s, _)| *s == a))
            .unwrap_or(0)
    }

    /// A section's title, above its first setting; the first right under the page's header,
    /// the others further apart from the section before.
    fn title(section: Section, first: bool, cx: &Context<Self>) -> AnyElement {
        div()
            .when(!first, |d| d.pt(space::S8))
            .text_scale(TextSize::Lg)
            .text_color(cx.theme().text)
            .child(section_name(section))
            .into_any_element()
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = self.wide(window);
        let blocks = self.blocks(wide, window, cx);
        // The sections of this frame, built once per frame (a handful of pairs).
        let shown: Vec<(Section, usize)> = blocks
            .iter()
            .enumerate()
            .filter_map(|(ix, (b, _))| match b {
                Block::Title(section) => Some((*section, ix)),
                _ => None,
            })
            .collect();
        // Sections that came or went: the header's menu, drawn before, says the right one on
        // the next frame.
        if shown != self.index.shown {
            self.index.shown = shown;
            window.request_animation_frame();
        }
        let before = self.active_section;
        // A setting the palette asked for, or a section the index did, brought to the top for a
        // few frames: the blocks above it settle over the first ones (fields, gauges measured).
        let asked = match (self.revealing_setting.take(), self.revealing_section.take()) {
            (Some((setting, frames)), _) => Some((Block::Setting(setting), frames, true)),
            (None, Some((section, frames))) => Some((Block::Title(section), frames, false)),
            (None, None) => None,
        };
        let bringing = asked.is_some();
        if let Some((block, frames, setting)) = asked
            && let Some(ix) = blocks.iter().position(|(b, _)| *b == block)
        {
            self.scroll.scroll_to_top_of_item(ix);
            if frames > 1 {
                match block {
                    Block::Setting(s) if setting => self.revealing_setting = Some((s, frames - 1)),
                    Block::Title(s) => self.revealing_section = Some((s, frames - 1)),
                    _ => {}
                }
                window.request_animation_frame();
            } else {
                self.index.settled(&self.scroll);
            }
        }
        if !bringing {
            self.reveal_open_row(window);
        }
        self.active_section = self.index.active(&self.scroll);
        // The spy reads the last frame's places: once the section in view changed (the page
        // laid out again, a row opened), one more frame says it right, here and in the
        // header's menu (drawn before the spy read the page).
        if self.active_section != before {
            window.request_animation_frame();
        }
        let index = wide.then(|| self.render_index(self.active_section, window, cx));
        let page = size::PAGE_INDEX + space::S8 + size::PAGE_NARROW;
        let scroller = div()
            .id("settings")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap(space::S6)
            .px(space::S6)
            .py(space::S8)
            .children(blocks.into_iter().map(|(_, block)| {
                // Each row stretches to the page; in it, a definite width (shrunk to fit a
                // narrow window): what is laid out in shares of it, a gauge's fill first, has a
                // width to take its share of. Wide, the room of the index on its left.
                let column = div()
                    .w(size::PAGE_NARROW)
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(block);
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .map(|d| match wide {
                        true => d.child(
                            div()
                                .w(page)
                                .flex()
                                .child(div().flex_none().w(size::PAGE_INDEX + space::S8))
                                .child(column),
                        ),
                        false => d.child(column),
                    })
            }));
        div()
            .relative()
            .size_full()
            // First, for the keyboard: Tab goes from the index into the page.
            .when_some(index, |d, index| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .px(space::S6)
                        .py(space::S8)
                        .flex()
                        .justify_center()
                        .child(div().w(page).flex().child(index)),
                )
            })
            .child(scroller)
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
            let max = self.scroll.max_offset().height;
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
                let y = offset.y - shift;
                let y = if y < -max {
                    -max
                } else if y > px(0.) {
                    px(0.)
                } else {
                    y
                };
                self.scroll.set_offset(point(offset.x, y));
            }
        }
        self.revealing_row -= 1;
        if self.revealing_row > 0 {
            window.request_animation_frame();
        }
    }
}
