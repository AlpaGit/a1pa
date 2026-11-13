//! The settings' index in a wide window, in the conversation list's place (AGENTS.md §3: the
//! calm first, the list has no use while the settings show): the window draws its top row
//! ("Back", the room that moves the window) and this view the sections under it.

use alpaa_ui::space;
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Window, div,
};

use super::Settings;

pub struct SettingsNav {
    settings: Entity<Settings>,
    _observe: Subscription,
}

impl SettingsNav {
    pub fn new(settings: Entity<Settings>, cx: &mut Context<Self>) -> Self {
        // Drawn again with the page: the section shown, the cursor.
        let observe = cx.observe(&settings, |_, _, cx| cx.notify());
        Self {
            settings,
            _observe: observe,
        }
    }
}

impl Render for SettingsNav {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .settings
            .update(cx, |s, cx| s.render_index_rows(true, false, window, cx));
        div()
            .flex_1()
            .min_h_0()
            .px(space::S2)
            .pt(space::S2)
            .flex()
            .flex_col()
            .child(rows)
    }
}
