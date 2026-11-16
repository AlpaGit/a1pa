//! Where coding agents' child apps open. Existing agent calls finish on their original desktop.

use alpaa_engine::bench::{available, said};
use alpaa_engine::config::Config;
use alpaa_engine::setting_list::{Change, Setting};
use alpaa_ui::Segmented;
use gpui::{Context, Div};

use super::{Settings, rows};

impl Settings {
    pub(super) fn render_agent_apps(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        if !available() {
            return self.tagged(
                Setting::AgentApps,
                rows::row(said::apps(), Some(said::unavailable()), gpui::div(), cx),
            );
        }
        // Two labels owned by the segmented control, rebuilt with the interface's language.
        let choices = vec![said::in_bench().into(), said::on_desktop().into()];
        let control = Segmented::new("agent-apps", choices, usize::from(config.apps_on_desktop()))
            .on_pick(cx.listener(|this, picked: &usize, _, cx| {
                this.model
                    .read(cx)
                    .engine
                    .apply_setting(Change::AgentApps(*picked == 1));
                cx.notify();
            }));
        self.tagged(
            Setting::AgentApps,
            rows::row(said::apps(), Some(said::compatibility()), control, cx),
        )
    }
}
