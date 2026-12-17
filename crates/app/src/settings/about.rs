//! The "About" section: a1pa's version and the version before kept beside it (read once when
//! the page shows), its updates (the setting, where they stand, a look now or the restart on the
//! version in place: `alpaa_engine::update`), the diagnostic to copy and the folder of its logs.

use alpaa_engine::setting_list::{Change, Setting};
use alpaa_engine::update::{Update, said};
use alpaa_ui::{ActiveTheme, Button, StyledExt, TextSize};
use gpui::{AppContext, Context, Div, IntoElement, ParentElement, SharedString, Styled, div};

use super::{Settings, rows};
use crate::strings as s;

/// "a1pa" and the version this build carries, made once.
fn about_version() -> &'static str {
    static SAID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    // Owned: built once for the process, borrowed by every frame after.
    SAID.get_or_init(|| format!("a1pa {}", alpaa_engine::update::version_shown()))
}

impl Settings {
    /// Reads, off the window's thread, whether the version before is kept beside this one.
    pub(super) fn read_previous(&mut self, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async { alpaa_engine::versions::previous_kept() });
        cx.spawn(async move |this, cx| {
            let kept = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.previous_kept != Some(kept) {
                    this.previous_kept = Some(kept);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn render_about(&self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().text_muted;
        let value =
            |text: &'static str| div().text_scale(TextSize::Sm).text_color(muted).child(text);
        // Read when the page is made (`Settings::new`), a moment before it can show: nothing
        // to say only until then.
        let previous = match self.previous_kept {
            Some(true) => Some(s::about_previous_kept()),
            Some(false) => Some(s::about_no_previous()),
            None => None,
        };
        let engine = &self.model.read(cx).engine;
        let auto = engine.auto_update_setting();
        let update = engine.update();
        // Allocated: the card's five rows, once per frame.
        let rows = vec![
            rows::row(s::about_version(), previous, value(about_version()), cx).into_any_element(),
            self.tagged(
                Setting::AutoUpdate,
                self.toggle(
                    said::auto(),
                    said::auto_hint(),
                    "about-auto-update",
                    auto,
                    Change::AutoUpdate(!auto),
                    cx,
                ),
            )
            .into_any_element(),
            self.render_update(&update, cx).into_any_element(),
            rows::row(
                s::about_diagnostic(),
                Some(s::about_diagnostic_hint()),
                Button::new("about-diagnostic", s::copy_diagnostic())
                    .small()
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::actions::CopyDiagnostic), cx)
                    }),
                cx,
            )
            .into_any_element(),
            rows::row(
                s::about_logs(),
                Some(s::about_logs_hint()),
                Button::new("about-logs", s::about_open_logs())
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                        // The data folder, where a1pa.log is written at its first warning.
                        // Owned: the path outlives the model's borrow (one, on a click).
                        let data = this.model.read(cx).engine.paths().data.clone();
                        cx.open_with_system(&data);
                    })),
                cx,
            )
            .into_any_element(),
        ];
        rows::card(None, rows, cx)
    }

    /// Where the updates stand, in a line under "Updates", and the one gesture it calls for:
    /// restarting on the version in place, else a look now where this build updates itself.
    fn render_update(&self, update: &Update, cx: &mut Context<Self>) -> Div {
        let line = said::line(update)
            .map(SharedString::from)
            .unwrap_or_else(|| SharedString::new_static(s::about_updates_hint()));
        let busy = matches!(
            update,
            Update::Checking | Update::Fetching { .. } | Update::Installing { .. }
        );
        let control = match update {
            Update::Ready { .. } => Some(
                // Not the primary action: the notice that says it offers it already.
                Button::new("about-restart", said::restart())
                    .small()
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::actions::RestartToUpdate), cx)
                    }),
            ),
            Update::Quiet | Update::Unavailable { .. } => None,
            _ => Some(
                Button::new("about-check", said::check_now())
                    .small()
                    .disabled(busy)
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::actions::CheckForUpdate), cx)
                    }),
            ),
        };
        rows::row_owned(
            SharedString::new_static(said::state()),
            Some(line),
            // The button itself as the row's control: a box around it would shrink it.
            match control {
                Some(button) => button.into_any_element(),
                None => div().into_any_element(),
            },
            cx,
        )
    }
}
