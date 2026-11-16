//! Independent entry points for permissions and for the agent's tools and orchestration.

use alpaa_ui::Button;

use super::*;

impl Composer {
    pub(in crate::composer) fn render_mode_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.draft_of.as_deref()?;
        let model = self.model.read(cx);
        if !model.modes_apply(id) && !model.python_only(id) {
            return None;
        }
        let (mode, _) = model.mode_of(id);
        let open = self
            .mode_menu
            .open
            .as_ref()
            .is_some_and(|o| !o.run && !o.agent);
        let button = Button::new("mode-picker", s::mode_label(mode))
            .ghost()
            .small()
            .menu(open)
            .on_click(
                cx.listener(|this, _, window, cx| this.open_mode_menu(false, false, window, cx)),
            )
            .when(!open, |b| b.tooltip(s::agent_mode()).shortcut(MODE_KEYS));
        // Permissions give way before the model's name in a tight composer.
        Some(
            div()
                .flex()
                .min_w_0()
                .map(|mut d| {
                    d.style().flex_shrink = Some(20.);
                    d
                })
                .child(button)
                .into_any_element(),
        )
    }

    pub(in crate::composer) fn render_agent_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.draft_of.as_ref()?;
        let open = self.mode_menu.open.as_ref().is_some_and(|o| o.agent);
        Some(
            Button::new("agent-picker", alpaa_engine::python::said::options())
                .ghost()
                .small()
                .menu(open)
                .on_click(
                    cx.listener(|this, _, window, cx| this.open_mode_menu(false, true, window, cx)),
                )
                .into_any_element(),
        )
    }
}
