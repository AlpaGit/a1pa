//! Agents started outside a1pa (`alpaa_engine::outside`): Claude Code or Codex in a terminal,
//! tied to the conversations by the user, who runs the command shown here once (a1pa never
//! writes in a CLI's settings). Each command shows whole, ready to copy.

use std::path::Path;

use alpaa_engine::outside::{Cli, command, said};
use alpaa_ui::{ActiveTheme, IconButton, IconName, StyledExt, TextSize, radius, space};
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, div};

use super::{Settings, rows};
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
    /// The card of the commands, under its title, one per CLI, each whole and ready to copy;
    /// what they do in a line under the card.
    pub(super) fn render_outside(&self, cx: &mut Context<Self>) -> Div {
        // Copied: the colors and the font the commands need (`Hsla` is `Copy`; the font's name a
        // count).
        let (code_bg, text, mono) = {
            let t = cx.theme();
            (t.code_bg, t.text, t.font_mono.clone())
        };
        // Allocated: the card's two rows, once per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(self.outside.len());
        for (cli, line) in &self.outside {
            // Copied: the handler's own share of the command (a count).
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
            let command = div()
                .flex()
                .items_start()
                .gap(space::S1)
                .child(
                    // Whole, wrapped: the user reads what they will run.
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(space::S3)
                        .py(space::S2)
                        .rounded(radius::SM)
                        .bg(code_bg)
                        // A shared string: a count, not a copy.
                        .font_family(mono.clone())
                        .text_scale(TextSize::Sm)
                        .text_color(text)
                        // Shared: a count on the page's own string, which the copy handler
                        // keeps too.
                        .child(line.clone()),
                )
                .child(
                    IconButton::new(("outside-copy", cli as usize), icon, label).on_click(
                        cx.listener(move |this, _, _, cx| this.copy_outside(cli, &line, cx)),
                    ),
                );
            parts.push(rows::block(name, None, command, cx).into_any_element());
        }
        rows::card(Some(said::outside_title()), parts, cx)
            .child(rows::note(said::outside_body(), cx))
    }

    /// Command `line` of `cli` copied, its button saying so a moment.
    fn copy_outside(&mut self, cli: Cli, line: &SharedString, cx: &mut Context<Self>) {
        // The clipboard takes an owned string.
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(line.to_string()));
        self.copied_outside = Some(cli);
        self.copied_seen = None;
        self.copied_install = None;
        // Kept: dropped, the task would never take the check back; a new click replaces it, and
        // its own timer.
        self._copied_reset = Some(cx.spawn(async move |this, cx| {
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
    }
}
