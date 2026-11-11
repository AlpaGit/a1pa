//! Agents started outside a1pa (`alpaa_engine::outside`): Claude Code or Codex in a terminal,
//! tied to the conversations by the user, who runs the command shown here once (a1pa never
//! writes in a CLI's settings). Each command shows whole, ready to copy.

use std::path::Path;

use alpaa_engine::outside::{Cli, command, said};
use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, radius, space};
use gpui::{Context, Div, ParentElement, SharedString, Styled, div};

use super::Settings;
use crate::strings as s;

/// The commands shown, made once with the page: this program, and the data folder of this run
/// (the server joins the same, whatever the CLI's environment).
pub(super) fn commands(data: &Path) -> [(Cli, SharedString); 2] {
    // The program's path, asked of the system once with the page; one it cannot say is named as
    // on the PATH (a repair, logged).
    let exe = std::env::current_exe().unwrap_or_else(|e| {
        tracing::warn!("this program's path is unknown ({e}): the commands name it a1pa");
        std::path::PathBuf::from("a1pa")
    });
    [Cli::ClaudeCode, Cli::Codex].map(|cli| (cli, command(cli, &exe, data).into()))
}

impl Settings {
    pub(super) fn render_outside(&self, cx: &mut Context<Self>) -> Div {
        // Copied: the rows' handlers borrow the view's context mutably.
        let theme = cx.theme().clone();
        let mut section = Self::section(said::outside_title(), cx).child(
            div()
                .text_scale(TextSize::Md)
                .text_color(theme.text_muted)
                .child(said::outside_body()),
        );
        for (cli, line) in &self.outside {
            let (cli, line) = (*cli, line.clone());
            let copied = self.copied_outside == Some(cli);
            let (icon, label) = match copied {
                true => (IconName::Check, s::copied()),
                false => (IconName::Copy, s::found_copy()),
            };
            let name = match cli {
                Cli::ClaudeCode => "Claude Code",
                Cli::Codex => "Codex",
            };
            section = section.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(space::S1)
                            .child(
                                // Whole, wrapped: the user reads what they will run.
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px(space::S2)
                                    .py(space::S1)
                                    .rounded(radius::SM)
                                    .bg(theme.code_bg)
                                    // A shared string: a count, not a copy.
                                    .font_family(theme.font_mono.clone())
                                    .text_scale(TextSize::Sm)
                                    .text_color(theme.text)
                                    // Shared: a count on the page's own string, which the
                                    // copy handler keeps too.
                                    .child(line.clone()),
                            )
                            .child(
                                IconButton::new(("outside-copy", cli as usize), icon, label)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        // The clipboard takes an owned string.
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            line.to_string(),
                                        ));
                                        this.copied_outside = Some(cli);
                                        this.copied_seen = None;
                                        this.copied_install = None;
                                        // Kept: dropped, the task would never take the check
                                        // back; a new click replaces it, and its own timer.
                                        this._copied_reset =
                                            Some(cx.spawn(async move |this, cx| {
                                                cx.background_executor()
                                                    .timer(crate::clock::COPIED_FOR)
                                                    .await;
                                                this.update(cx, |this, cx| {
                                                    this.copied_outside = None;
                                                    this.copied_install = None;
                                                    this.copied_seen = None;
                                                    cx.notify();
                                                })
                                                .ok();
                                            }));
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        section
    }
}
