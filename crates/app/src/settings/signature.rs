//! The signature color ("Accent color", the user's words): a decorative touch, pink by default
//! (AGENTS.md §4). The settings show the presets and none as swatches, then a field for a color
//! of one's own; each applies at once, fading in. The window's values come from the engine's
//! presets and fitting (`alpaa_engine::palette::signature`), so the window and the terminal draw
//! the same colors, and a choice made in a terminal shows here as well.

use std::sync::Arc;

use alpaa_engine::config::Config;
use alpaa_engine::palette::{Preset, Rgba, Signature, signature};
use alpaa_ui::theme::SignatureColors;
use alpaa_ui::{ActiveTheme, Swatch, TextArea, TextAreaEvent, TextSize, radius, size, space};
use gpui::{
    App, AppContext, Context, Div, Entity, Focusable, Hsla, ParentElement, SharedString, Styled,
    Subscription, Window, div, prelude::FluentBuilder,
};

use super::Settings;
use crate::model::{Change, Model};

fn hsla(c: Rgba) -> Hsla {
    gpui::rgba(c.0).into()
}

/// The window's signature for each appearance; transparent for none. On a theme of one's own
/// (`made_from`), fitted to its palette, whichever its appearance.
pub fn signature_colors(signature: &Signature, made_from: Option<(u32, u32)>) -> SignatureColors {
    if let Some((background, accent)) = made_from {
        let on_own = signature
            .color_for(&alpaa_engine::palette::own(background, accent).palette)
            .map_or(Hsla::transparent_black(), hsla);
        return SignatureColors {
            dark: on_own,
            light: on_own,
        };
    }
    let of = |dark| {
        signature
            .color(dark)
            .map_or(Hsla::transparent_black(), hsla)
    };
    SignatureColors {
        dark: of(true),
        light: of(false),
    }
}

/// Sets the signature color, kept in the settings, drawn at once in every window (and in the
/// terminals, which read the settings).
pub fn set_signature(signature: Signature, model: &Entity<Model>, cx: &mut App) {
    let made_from = cx.theme().made_from;
    alpaa_ui::theme::set_signature(signature_colors(&signature, made_from), cx);
    model.read(cx).engine.set_signature(signature);
}

/// The settings' signature in every window, now and whenever they change (from a terminal too:
/// each change of the settings comes with the connectors).
pub fn follow_signature(model: &Entity<Model>, cx: &mut App) {
    let now = model.read(cx).engine.config().signature();
    let made_from = cx.theme().made_from;
    alpaa_ui::theme::set_signature(signature_colors(&now, made_from), cx);
    cx.subscribe(model, |model, change: &Change, cx| {
        if *change == Change::Connectors {
            let now = model.read(cx).engine.config().signature();
            let made_from = cx.theme().made_from;
            alpaa_ui::theme::set_signature(signature_colors(&now, made_from), cx);
        }
    })
    // For the app's whole life, as the window's model.
    .detach();
}

/// The field for a color of one's own, holding the one in use (empty for a preset), as the
/// settings say whenever it is not being typed in. Six digits apply as they are typed; three
/// (`#f0a`) wait for Enter or for the field to be left, so a color being typed never flashes
/// through its first digits.
pub(super) fn own_field(
    model: &Entity<Model>,
    window: &mut Window,
    cx: &mut Context<Settings>,
) -> (Entity<TextArea>, Vec<Subscription>) {
    let field = cx.new(|cx| {
        TextArea::new(window, cx)
            .placeholder_fn(signature::names::own_placeholder)
            .text_size(TextSize::Sm)
            .max_lines(1)
            .submit_on_enter(true)
    });
    show_own(&field, model, cx);
    let typed = cx.subscribe(
        &field,
        |this: &mut Settings, field, ev: &TextAreaEvent, cx| {
            let text = field.read(cx).text().to_string();
            let whole = text.trim().trim_start_matches('#').len() == 6;
            let rgb = match ev {
                TextAreaEvent::Changed if whole => signature::parse_hex(&text),
                TextAreaEvent::Submit | TextAreaEvent::Blurred => signature::parse_hex(&text),
                _ => None,
            };
            if let Some(rgb) = rgb {
                set_signature(Signature::Own(rgb), &this.model, cx);
                cx.notify();
            }
            // Left with the color in use (or emptied): it shows that color, as written.
            if matches!(ev, TextAreaEvent::Blurred) && (rgb.is_some() || text.trim().is_empty()) {
                show_own(&field, &this.model, cx);
            }
        },
    );
    let followed = cx.subscribe_in(
        model,
        window,
        |this: &mut Settings, _, change: &Change, window, cx| {
            let typing = this.own.read(cx).focus_handle(cx).is_focused(window);
            if *change == Change::Connectors && !typing {
                show_own(&this.own, &this.model, cx);
            }
        },
    );
    (field, vec![typed, followed])
}

/// The color of one's own in use into the field, as written; empty for anything else.
fn show_own(field: &Entity<TextArea>, model: &Entity<Model>, cx: &mut App) {
    let want = match model.read(cx).engine.config().signature() {
        Signature::Own(rgb) => format!("#{rgb:06x}"),
        _ => String::new(),
    };
    if field.read(cx).text() != want {
        field.update(cx, |f, cx| f.set_text(want, cx));
    }
}

impl Settings {
    pub(super) fn render_signature(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        // A share of the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        let chosen = match config.signature() {
            // What a newer version wrote is drawn as the default: shown as it.
            Signature::Other(_) => Signature::default(),
            other => other,
        };
        let own = matches!(chosen, Signature::Own(_));
        let choices = Preset::ALL
            .into_iter()
            .map(Signature::Preset)
            .chain([Signature::Off]);
        let swatches = choices.map(|choice| {
            // Shares of the model and the field (counts): each swatch's handler owns its own.
            let model = self.model.clone();
            let field = self.own.clone();
            Swatch::new(
                SharedString::from(format!("signature-{}", choice.key())),
                match theme.made_from {
                    Some((background, accent)) => {
                        choice.color_for(&alpaa_engine::palette::own(background, accent).palette)
                    }
                    None => choice.color(theme.is_dark()),
                }
                .map(hsla),
                choice.label(),
            )
            .selected(choice == chosen)
            .on_click(move |_, _, cx| {
                field.update(cx, |f, cx| f.clear(cx));
                set_signature(choice.clone(), &model, cx);
            })
        });
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::S1)
            .children(swatches)
            .child(
                // A color of one's own, as it is drawn (fitted to the theme) beside it.
                div()
                    .ml(space::S2)
                    .w(size::COLOR_FIELD)
                    .h(size::CONTROL_SM)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .px(space::S2)
                    .rounded(radius::SM)
                    // On the card's surface, the field on the page's background.
                    .bg(theme.bg_app)
                    .when(own, |d| {
                        d.child(
                            div()
                                .size(size::DOT)
                                .flex_none()
                                .rounded(radius::FULL)
                                .bg(theme.signature),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(self.own.clone())),
            );
        super::rows::block(
            signature::names::title(),
            Some(crate::strings::signature_hint()),
            row,
            cx,
        )
    }
}
