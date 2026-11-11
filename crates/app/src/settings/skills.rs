//! Settings > Skills: a1pa's skills and the user's own (`alpaa_engine::skills`), each with its
//! state in the conversation shown (and what made it so) and how the user wants it, set from
//! one menu per skill (Auto, Always, Offered, Off); the conversation the states are of, and
//! whether its agent gets them; the folder of the user's own. The list is read off the UI
//! thread (it reads that folder and walks the conversation's folders) when the page shows and
//! after each change.

use std::sync::Arc;

use alpaa_engine::skills::{Mode, SkillView, State, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, MenuEntry, MenuItem, PointerMenu, StyledExt, TextSize,
    radius, size, space,
};
use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::Settings;

impl Settings {
    /// Reads the skills again, off the UI thread, for the conversation shown.
    pub(super) fn read_skills(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        // Shared with the read, which outlives this call; the id copied for it.
        let (engine, id) = (Arc::clone(&m.engine), m.current.clone());
        self.skills_read = Some(cx.spawn(async move |this, cx| {
            let skills = cx
                .background_executor()
                .spawn(async move { engine.skills(id.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                this.skills = skills;
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn render_skills(&self, cx: &mut Context<Self>) -> Div {
        // Cloned: the theme's colors, read while the rows are built.
        let theme = cx.theme().clone();
        let head = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                // Shrinks and wraps, so the button beside it always shows.
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(said::body()),
            )
            .child(
                Button::new("skills-folder", said::open_folder())
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                        let folder = this.model.read(cx).engine.skills_folder();
                        // Made when missing and shown, off the UI thread (the disk, a program).
                        cx.background_executor()
                            .spawn(async move { alpaa_engine::skills::show_folder(&folder) })
                            .detach();
                    })),
            );
        let m = self.model.read(cx);
        let title =
            m.current
                .as_deref()
                .and_then(|id| m.meta(id))
                .map(|meta| match meta.title.as_str() {
                    "" => said::untitled(),
                    t => t,
                });
        let of = (!self.skills.list.is_empty()).then(|| {
            super::wrapping(said::states_of(title, self.skills.reaches))
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
        });
        let rows = self
            .skills
            .list
            .iter()
            .map(|v| self.skill_row(v, &theme, cx));
        Self::untitled()
            .child(head)
            .children(of)
            .child(div().flex().flex_col().gap(space::S1).children(rows))
    }

    /// A skill: its name (and whose), its state here, what it is for, and the menu of its
    /// modes.
    fn skill_row(&self, v: &SkillView, theme: &alpaa_ui::Theme, cx: &mut Context<Self>) -> Div {
        let state = match (v.state, self.skills.reaches) {
            (State::Absent, _) | (_, false) => theme.text_faint,
            _ => theme.text_muted,
        };
        let open = self.skill_menu.as_ref().is_some_and(|(n, _)| *n == v.name);
        // Owned: the handler names the skill whose menu it opens.
        let (name, mode) = (v.name.clone(), v.mode);
        let button = Button::new(
            // Allocated: the button's id, once per drawing.
            SharedString::from(format!("skill-mode-{}", v.name)),
            said::mode(v.mode),
        )
        .small()
        .variant(ButtonVariant::Ghost)
        .menu(open)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_skill_menu(&name, mode, window, cx);
        }));
        // A flex column of its own: the button keeps its label's width, and its menu opens under
        // it.
        let follows = v.name == alpaa_engine::skills::REVIEW && !v.own;
        let button = match follows {
            true => div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(said::review_follows())
                .into_any_element(),
            false => button.into_any_element(),
        };
        let modes = div().flex().flex_col().flex_none().child(button).when_some(
            self.skill_menu.as_ref().filter(|(n, _)| *n == v.name),
            |d, (_, menu)| d.child(menu.render()),
        );
        // The name, whose, the state and the menu on one line; the description under them, in a
        // box as wide as the row, measured at the width it is drawn at.
        let head = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap_x(space::S2)
                    .child(
                        div()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text)
                            // Cloned: the row's own copy of the name.
                            .child(v.name.clone()),
                    )
                    .when(v.own, |d| {
                        d.child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(said::own()),
                        )
                    })
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(state)
                            .child(said::state_with(v.state, v.reason.as_ref())),
                    ),
            )
            .child(modes);
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .px(space::S4)
            .py(space::S2)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .child(head)
            .child(
                super::wrapping(
                    // Cloned: the row's own copy of the description, whole.
                    v.description.clone(),
                )
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted),
            )
    }

    /// Opens the menu of skill `name`'s modes under its button, `mode` checked; a mode chosen
    /// is set at once and the states read again.
    fn open_skill_menu(
        &mut self,
        name: &str,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((was, menu)) = self.skill_menu.take() {
            menu.close(window, cx);
            if was == name {
                cx.notify();
                return;
            }
        }
        let weak = cx.entity().downgrade();
        // The menu owns its items.
        let entries: Vec<MenuEntry> = Mode::ALL
            .into_iter()
            .map(|m| {
                // Cloned: each item's handler owns the skill and the page it sets.
                let (skill, weak) = (name.to_string(), weak.clone());
                MenuItem::new(said::mode(m))
                    .detail(said::mode_about(m))
                    .checked(m == mode)
                    .on_select(move |_, cx| {
                        weak.update(cx, |this, cx| {
                            this.model.read(cx).engine.set_skill(&skill, m);
                            this.read_skills(cx);
                        })
                        .ok();
                    })
                    .into()
            })
            .collect();
        let menu = PointerMenu::open(
            entries,
            None,
            window,
            cx,
            |this: &mut Settings, window, cx| {
                if let Some((_, menu)) = this.skill_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        )
        .width(size::PICKER_WIDTH, cx);
        // Owned: the page keeps which skill's menu is open.
        self.skill_menu = Some((name.to_string(), menu));
        cx.notify();
    }
}
