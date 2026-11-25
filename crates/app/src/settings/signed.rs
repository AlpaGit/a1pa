//! Who an opened account's card says it is signed in as, under its line (docs/CONNECTORS.md §1.2
//! and §3), each in one calm sentence: the same account as another, with "Sign in again" on the
//! one to fix; else one that follows its CLI's sign-in on this computer, with "Separate"; and an
//! identity that changed behind it, for a while. The words are the engine's
//! (`providers::signed`), the same in the terminal.

use alpaa_engine::ConnectorView;
use alpaa_engine::providers::{said, signed};
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, IconName, StyledExt, TextSize, space};
use gpui::{Context, Div, ParentElement, SharedString, Styled, div};

use super::Settings;

impl Settings {
    /// `v`'s lines of who it is signed in as, among `views`; None: nothing to say.
    pub(super) fn signed_lines(
        &self,
        v: &ConnectorView,
        views: &[ConnectorView],
        now: i64,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // The sentence, built for the frame, and the action that fixes it: (its words, its
        // tooltip, whether the user must act).
        let (said_line, action) = match signed::twin(v, views) {
            Some(t) => (
                signed::same_as().replace("{name}", &t.other.config.name),
                t.fix
                    .then_some((said::reconnect(), signed::again_tip(), true)),
            ),
            None if v.follows_cli => (
                signed::follows().replace("{cli}", said::cli_name(v.config.kind)),
                Some((signed::apart(), signed::apart_tip(), false)),
            ),
            None => (String::new(), None),
        };
        let changed = v.usage.changed(now).map(|(was, who)| {
            signed::changed()
                .replace("{who}", who)
                .replace("{was}", was)
        });
        if said_line.is_empty() && changed.is_none() {
            return None;
        }
        // Two colors (Copy), read before the button's handler borrows the context mutably.
        let (warning, muted) = {
            let theme = cx.theme();
            (theme.warning, theme.text_muted)
        };
        // Its login apart under way, as the engine says it to every interface.
        let busy = v.apart;
        let needs = action.is_some_and(|(_, _, needs)| needs);
        let button =
            action.map(|(label, tip, _)| {
                // Owned by the click handler, which outlives this frame: the id copied.
                let id = v.config.id.clone();
                // Built for the frame: the button's id, stable as the connector's.
                // At work, it says so in its own words.
                let label = if busy { said::signing_in_now() } else { label };
                Button::new(SharedString::from(format!("apart-{id}")), label)
                    .variant(ButtonVariant::Secondary)
                    .small()
                    .icon(IconName::LogIn)
                    .busy(busy)
                    .tooltip(tip)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.read(cx).engine.sign_in_apart(&id)
                    }))
            });
        let line = |text: String, color| {
            div()
                .flex_1()
                .min_w_0()
                .text_scale(TextSize::Sm)
                .text_color(color)
                .child(text)
        };
        let first = (!said_line.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap(space::S3)
                .child(line(
                    said_line,
                    if needs && !busy { warning } else { muted },
                ))
                .children(button)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .children(first)
                .children(changed.map(|c| div().flex().child(line(c, muted)))),
        )
    }
}
