//! Settings > Skills: a1pa's skills and the user's own (`alpaa_engine::skills`), each with its
//! state in the conversation shown (and what made it so) and how the user wants it, set from
//! one menu per skill (Auto, Always, Offered, Off); the conversation the states are of, and
//! whether its agent gets them; the folder of the user's own. The list is read off the UI
//! thread (it reads that folder and walks the conversation's folders) when the page shows and
//! after each change.

use std::sync::Arc;

use alpaa_engine::skills::{Mode, SkillView, State, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, MenuEntry, MenuItem, OneLine, PointerMenu, StyledExt,
    TextSize, size, space,
};
use gpui::{
    AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::{Settings, rows};
use crate::strings as s;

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

    /// Two cards: the folder of the user's own (what skills are, and the button that opens it),
    /// then a row per skill; under them, the conversation the states are of.
    pub(super) fn render_skills(&self, cx: &mut Context<Self>) -> Div {
        let folder = Button::new("skills-folder", said::open_folder())
            .small()
            .on_click(cx.listener(|this, _, _, cx| {
                let folder = this.model.read(cx).engine.skills_folder();
                // Made when missing and shown, off the UI thread (the disk, a program).
                cx.background_executor()
                    .spawn(async move { alpaa_engine::skills::show_folder(&folder) })
                    .detach();
            }));
        let head = rows::row(s::skills_folder(), Some(said::body()), folder, cx);
        let m = self.model.read(cx);
        let title =
            m.current
                .as_deref()
                .and_then(|id| m.meta(id))
                .map(|meta| match meta.title.as_str() {
                    "" => said::untitled(),
                    t => t,
                });
        // Allocated: the line's words, once per frame.
        let of = (!self.skills.list.is_empty())
            .then(|| rows::note(said::states_of(title, self.skills.reaches), cx));
        // Allocated: a row per skill, once per frame.
        let list: Vec<AnyElement> = self
            .skills
            .list
            .iter()
            .map(|v| self.skill_row(v, cx).into_any_element())
            .collect();
        // Allocated: the first card's one row, once per frame.
        let mut cards = div().flex().flex_col().gap(space::S6).child(rows::card(
            None,
            vec![head.into_any_element()],
            cx,
        ));
        if !list.is_empty() {
            cards = cards.child(rows::card(None, list, cx).children(of));
        }
        cards
    }

    /// A skill: its name (and whose) and its state, the menu of its modes on the right; what it
    /// is for under them.
    fn skill_row(&self, v: &SkillView, cx: &mut Context<Self>) -> Div {
        // Copied: the colors the row needs (`Hsla` is `Copy`).
        let (text, muted, faint) = {
            let t = cx.theme();
            (t.text, t.text_muted, t.text_faint)
        };
        let state = match (v.state, self.skills.reaches) {
            (State::Absent, _) | (_, false) => faint,
            _ => muted,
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
        .variant(ButtonVariant::Secondary)
        .menu(open)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_skill_menu(&name, mode, window, cx);
        }));
        // The review's skill and the hard cutover's follow their own settings, not a mode.
        let follows = match v.name.as_str() {
            _ if v.own => None,
            alpaa_engine::skills::REVIEW => Some(said::review_follows()),
            alpaa_engine::skills::CUTOVER | alpaa_engine::skills::CUTOVER_FEATURE => {
                Some(alpaa_engine::cutover::said::follows())
            }
            _ => None,
        };
        let button = match follows {
            Some(words) => div()
                .text_scale(TextSize::Sm)
                .text_color(faint)
                .child(words)
                .into_any_element(),
            None => button.into_any_element(),
        };
        // A flex column of its own: the button keeps its label's width, and its menu opens under
        // it.
        let modes = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_end()
            .child(button)
            .when_some(
                self.skill_menu.as_ref().filter(|(n, _)| *n == v.name),
                |d, (_, menu)| d.child(menu.render()),
            );
        // The name, whose and the state on one line beside the menu; the description under
        // them, as wide as the card's rows. One line, not a wrapping one: under GPUI 0.2.2 a
        // wrapping row of texts left 12 px more under each skill than under a setting's row.
        let head = div()
            .w_full()
            .min_h(size::CONTROL_SM)
            .flex()
            .items_center()
            .gap(space::S4)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_x(space::S2)
                    .child(
                        div()
                            .flex_none()
                            .text_scale(TextSize::Md)
                            .text_color(text)
                            // Cloned: the row's own copy of the name.
                            .child(v.name.clone()),
                    )
                    .when(v.own, |d| {
                        d.child(
                            div()
                                .text_scale(TextSize::Sm)
                                .text_color(muted)
                                .child(said::own()),
                        )
                    })
                    // Cut at the room there is: a reason may name a long folder. Flex: a block
                    // holding a line in a row is laid out at no width when the row measures it.
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(state)
                            .child(OneLine::new(said::state_with(v.state, v.reason.as_ref()))),
                    ),
            )
            .child(modes);
        div()
            .w_full()
            .px(space::S4)
            .py(space::S3)
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(head)
            // Cloned: the row's own copy of the description, whole.
            .child(rows::hint_line(v.description.clone().into(), cx))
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
