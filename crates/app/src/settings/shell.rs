//! The shell coding agents run their commands in, on Windows (`Config::agent_shell`): Bash by
//! default, PowerShell if the user picks it, here or from the palette. Under it, a line says
//! what Codex does (it knows only PowerShell), and one while Git Bash is not on the machine:
//! a1pa installing its own copy, a try that failed, or none to install (`own_git`).

use alpaa_engine::config::AgentShell;
use alpaa_engine::setting_list::Change;
use alpaa_engine::shell::said;
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, StyledExt, TextSize, space};
use gpui::{Context, Div, ParentElement, Styled, div, prelude::FluentBuilder};

use super::Settings;

impl Settings {
    /// None outside Windows: the agents' CLIs keep their own shell there.
    pub(super) fn render_shell(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !cfg!(windows) {
            return None;
        }
        // The settings copied out of the engine's lock, for one value (as every section reads
        // them); Git Bash as the engine last looked for it, never looked for here.
        let engine = &self.model.read(cx).engine;
        let shell = engine.config().agent_shell;
        // The state copied out of the engine's lock, for the one line it makes.
        let bash_line = said::bash_line(shell, &engine.git_bash());
        let muted = cx.theme().text_muted;
        let choice = |id: &'static str, label: &'static str, value: AgentShell| {
            Button::new(id, label)
                .variant(if shell == value {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .read(cx)
                        .engine
                        .apply_setting(Change::AgentShell(value));
                    cx.notify();
                }))
        };
        let line = |text: std::borrow::Cow<'static, str>| {
            // Built for the line shown, where the text was made for it (a static one is not).
            let text: gpui::SharedString = text.into();
            div().text_scale(TextSize::Sm).text_color(muted).child(text)
        };
        Some(
            Self::section(said::agent_shell(), cx)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S3)
                        .child(
                            // Shrinks and wraps, so the choices beside it always show.
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Md)
                                .text_color(muted)
                                .child(said::agent_shell_body()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(space::S2)
                                .child(choice("shell-bash", "Bash", AgentShell::Bash))
                                .child(choice(
                                    "shell-powershell",
                                    "PowerShell",
                                    AgentShell::PowerShell,
                                )),
                        ),
                )
                .when_some(bash_line, |d, text| d.child(line(text)))
                .child(line(said::agent_shell_codex().into())),
        )
    }
}
