//! The project's scripts and services in the git panel (`alpaa_engine::scripts`), at its foot,
//! when the panel shows the folder they come from: one row each, its name, where it stands and
//! a button that runs or stops it; a click on the row shows the end of its output just above it,
//! read again each second while it shows (only its changes cross from the engine). The block
//! grows upward from the actions, and an output takes its full height at once: the row clicked
//! and those under it stay where they are (AGENTS.md §3.5).

use std::time::Duration;

use alpaa_engine::scripts::{Run, said};
use alpaa_ui::{ActiveTheme, IconButton, IconName, OneLine, StyledExt, TextSize, radius, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::GitPanel;

/// How often an output that shows is read again.
const READ: Duration = Duration::from_secs(1);
/// The lines of an output shown, from its end: its box always holds this many.
pub(super) const LINES: usize = 12;

/// The script whose output shows (its conversation and name), and what was read of it.
#[derive(Default)]
pub(super) struct ScriptOut {
    pub open: Option<(String, String)>,
    /// The last change read, and the output's last `LINES` lines as read (None: none yet).
    seq: u64,
    lines: Option<Vec<SharedString>>,
}

impl GitPanel {
    /// The scripts' block; nothing while none is declared, or while the panel shows another
    /// folder than theirs (an unreadable file says why).
    pub(super) fn render_scripts(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let theme = cx.theme();
        let m = self.model.read(cx);
        let scripts = match m.scripts_shown()? {
            Ok(listed) if listed.scripts.is_empty() => return None,
            Ok(listed) => {
                let shown = m.folder()?;
                if !alpaa_engine::scripts::holds(&listed.root, &shown) {
                    return None;
                }
                &listed.scripts
            }
            Err(why) => {
                return Some(
                    div()
                        .px(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(said::unoffered(why))
                        .into_any_element(),
                );
            }
        };
        let open = self
            .script_out
            .open
            .as_ref()
            .filter(|(of, _)| m.current.as_deref() == Some(of.as_str()))
            .map(|(_, name)| name.as_str());
        let mut rows = div().flex().flex_col().gap(space::S1);
        for script in scripts {
            let run = m.script_run(&script.name);
            let running = run.is_some_and(|r| r.state.running());
            let opened = open == Some(script.name.as_str());
            let failed = run.is_some_and(|r| r.state.failed());
            if opened {
                rows = rows.child(self.render_output(run, cx));
            }
            // Shared with the handlers: the name, cloned once per row drawn.
            let name: SharedString = script.name.clone().into();
            let (n1, n2) = (name.clone(), name.clone());
            let act = match running {
                true => (IconName::Stop, said::stop()),
                false => (IconName::Play, said::start()),
            };
            let row = div()
                // Allocated: the row's id, once per row drawn (a few).
                .id(SharedString::from(format!("script-{name}")))
                .h(alpaa_ui::size::CONTROL_SM)
                .px(space::S2)
                .rounded(radius::SM)
                .flex()
                .items_center()
                .gap(space::S2)
                .cursor_pointer()
                .hover(|d| d.bg(theme.bg_hover))
                .when(opened, |d| d.bg(theme.bg_active))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_script(&n1, cx)))
                .child(
                    div()
                        .flex_none()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text)
                        .child(name.clone()),
                )
                .when(script.service, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(said::service()),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .justify_end()
                        .text_scale(TextSize::Xs)
                        .text_color(if failed {
                            theme.danger
                        } else {
                            theme.text_faint
                        })
                        .children(run.map(|r| OneLine::new(said::state(r)))),
                )
                .child(
                    // One id whatever it does: Run then Stop keeps the keyboard's focus on it.
                    IconButton::new(
                        // Allocated: the button's id, once per row drawn.
                        SharedString::from(format!("script-act-{name}")),
                        act.0,
                        act.1,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The button's own: the row under it does not open its output too.
                        cx.stop_propagation();
                        this.model.update(cx, |m, cx| match running {
                            true => m.stop_script(&n2),
                            false => m.start_script(&n2, cx),
                        });
                    })),
                );
            rows = rows.child(row);
        }
        // Whole: when the panel lacks height, the blocks over the actions scroll together
        // (`foot`), held to their bottom, so an output that opens grows upward still.
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .child(
                    div()
                        .px(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(said::title()),
                )
                .child(rows)
                .into_any_element(),
        )
    }

    /// The end of the open script's output, in the code's font, `LINES` lines high whatever it
    /// holds; a word while none came.
    fn render_output(&self, run: Option<&Run>, cx: &Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme();
        let lines = self
            .script_out
            .lines
            .as_deref()
            .filter(|l| run.is_some() && !l.is_empty());
        div()
            .mx(space::S2)
            .px(space::S2)
            .py(space::S1)
            .h(TextSize::Xs.line_height() * LINES as f32 + space::S2)
            .overflow_hidden()
            .rounded(radius::SM)
            .bg(theme.code_bg)
            .flex()
            .flex_col()
            .justify_end()
            // A share of the theme's font name.
            .font_family(theme.font_mono.clone())
            .text_scale(TextSize::Xs)
            .text_color(theme.text_muted)
            .map(|d| match lines {
                // Shared: each line's text, read once per change.
                Some(lines) => d.children(lines.iter().map(|l| OneLine::new(l.clone()))),
                None => d.child(div().text_color(theme.text_faint).child(said::no_output())),
            })
            .into_any_element()
    }

    /// Shows script `name`'s output (the palette's "Script output"), left as it is when it shows.
    pub fn show_script(&mut self, name: &str, cx: &mut Context<Self>) {
        let current = self.model.read(cx).current.clone();
        let shows = self
            .script_out
            .open
            .as_ref()
            .is_some_and(|(of, n)| Some(of) == current.as_ref() && n == name);
        if !shows {
            self.toggle_script(name, cx);
        }
    }

    /// The output goes: another conversation shown, the panel closed.
    pub(super) fn close_script(&mut self) {
        self.script_out = ScriptOut::default();
        self._script_read = None;
    }

    /// Shows or hides script `name`'s output; shown, it is read now and again each second while
    /// it shows (only what changed comes).
    fn toggle_script(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(id) = self.model.read(cx).current.clone() else {
            return;
        };
        let shows = self
            .script_out
            .open
            .as_ref()
            .is_some_and(|(of, n)| *of == id && n == name);
        self.close_script();
        if shows {
            cx.notify();
            return;
        }
        // Owned: the panel keeps which output shows, and the reading task the same.
        let open = (id, name.to_string());
        self.script_out.open = Some(open.clone());
        // Shared: the engine read from the task.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        self._script_read = Some(cx.spawn(async move |this, cx| {
            loop {
                let seen = this
                    .update(cx, |p, _| {
                        if p.script_out.open.as_ref() != Some(&open) {
                            return None;
                        }
                        // The panel closed: the output goes with it, nothing more is read.
                        if !p.is_open() {
                            p.script_out = ScriptOut::default();
                            return None;
                        }
                        Some(p.script_out.seq)
                    })
                    .ok()
                    .flatten();
                let Some(seen) = seen else {
                    return;
                };
                // Read off the window's thread: a lock and a copy of a few kilobytes.
                let read = {
                    // Shared and owned by the read: the engine, the ids.
                    let (engine, id, name) = (
                        std::sync::Arc::clone(&engine),
                        open.0.clone(),
                        open.1.clone(),
                    );
                    cx.background_executor()
                        .spawn(async move { engine.script_output(&id, &name, seen) })
                        .await
                };
                let went_on = this
                    .update(cx, |p, cx| {
                        if p.script_out.open.as_ref() != Some(&open) {
                            return false;
                        }
                        if let Some(out) = read
                            && out.seq != p.script_out.seq
                        {
                            p.script_out.seq = out.seq;
                            if let Some(text) = out.text {
                                p.script_out.lines = Some(last_lines(&text));
                            }
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !went_on {
                    return;
                }
                cx.background_executor().timer(READ).await;
            }
        }));
        cx.notify();
    }
}

/// The last `LINES` lines of an output that are not blank at its end, each shared with the row
/// that draws it.
fn last_lines(text: &str) -> Vec<SharedString> {
    let end = alpaa_engine::jobs::tail(text, LINES);
    // Allocated: a dozen lines at most, once per change read.
    end.lines()
        .map(|l| SharedString::from(l.to_string()))
        .collect()
}
