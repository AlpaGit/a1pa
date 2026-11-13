//! The shell coding agents run their commands in, on Windows (`Config::agent_shell`): Bash by
//! default, PowerShell if the user picks it, here or from the palette; a row of the agents'
//! card. Under it, a line says what Codex does (it knows only PowerShell), and one while Git
//! Bash is not on the machine: a1pa installing its own copy, a try that failed, or none to
//! install (`own_git`).

use alpaa_engine::config::{AgentShell, Config};
use alpaa_engine::setting_list::{Change, Setting};
use alpaa_engine::shell::said;
use alpaa_ui::{ActiveTheme, Segmented, StyledExt, TextSize};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder};

use super::{Settings, rows};

impl Settings {
    /// The shell's row and the lines under it; none outside Windows: the agents' CLIs keep
    /// their own shell there.
    pub(super) fn render_shell(&self, config: &Config, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !cfg!(windows) {
            return Vec::new();
        }
        // Git Bash as the engine last looked for it, never looked for here.
        let engine = &self.model.read(cx).engine;
        let shell = config.agent_shell;
        // The state copied out of the engine's lock, for the one line it makes.
        let bash_line = said::bash_line(shell, &engine.git_bash());
        let muted = cx.theme().text_muted;
        let shells = [AgentShell::Bash, AgentShell::PowerShell];
        let choice = Segmented::new(
            "agent-shell",
            // Allocated: the segment's two words, once per frame.
            vec!["Bash".into(), "PowerShell".into()],
            match shell {
                AgentShell::Bash => 0,
                AgentShell::PowerShell => 1,
            },
        )
        .on_pick(cx.listener(move |this, k: &usize, _, cx| {
            this.model
                .read(cx)
                .engine
                .apply_setting(Change::AgentShell(shells[*k]));
            cx.notify();
        }));
        let line = |text: std::borrow::Cow<'static, str>| {
            // Built for the line shown, where the text was made for it (a static one is not).
            let text: gpui::SharedString = text.into();
            super::wrapping(text)
                .text_scale(TextSize::Sm)
                .text_color(muted)
        };
        let row = rows::row(
            said::agent_shell(),
            Some(said::agent_shell_body()),
            choice,
            cx,
        );
        // Allocated: the row and its lines, once per frame.
        vec![
            self.tagged(Setting::AgentShell, row).into_any_element(),
            rows::under(
                div()
                    .flex()
                    .flex_col()
                    .gap(alpaa_ui::space::S1)
                    .when_some(bash_line, |d, text| d.child(line(text)))
                    .child(line(said::agent_shell_codex().into())),
            )
            .into_any_element(),
        ]
    }
}
