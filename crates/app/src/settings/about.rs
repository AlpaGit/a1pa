//! The "About" section: a1pa's version, how it updates (the version before kept beside it, read
//! once when the page shows), the diagnostic to copy and the folder of its logs.

use alpaa_ui::{ActiveTheme, Button, StyledExt, TextSize};
use gpui::{AppContext, Context, Div, IntoElement, ParentElement, Styled, div};

use super::{Settings, rows};
use crate::strings as s;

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
        let updates = match self.previous_kept {
            Some(true) => s::about_previous_kept(),
            Some(false) => s::about_no_previous(),
            None => "",
        };
        // Allocated: the card's four rows, once per frame.
        let rows = vec![
            rows::row(
                s::about_version(),
                None,
                value(concat!("a1pa ", env!("CARGO_PKG_VERSION"))),
                cx,
            )
            .into_any_element(),
            rows::row(
                s::about_updates(),
                Some(s::about_updates_hint()),
                value(updates),
                cx,
            )
            .into_any_element(),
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
}
