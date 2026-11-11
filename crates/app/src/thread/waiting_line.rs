//! The waiting line's look (`alpaa_engine::waiting`): a small mark that turns before the verb,
//! from the icon set, and the verb, both in the signature color (the user's choice, an exception
//! of AGENTS.md §4; the muted text's color without a signature), a lighter band running across
//! the verb's letters and back with a pause at each end (`shimmer_at`). Both step with the
//! working pulse, only while the window is shown (`live::pulse`), and stay still under reduced
//! motion.

use alpaa_engine::waiting::{shimmer, shimmer_at};
use alpaa_ui::{IconName, IconSize, StyledExt, TextSize, Theme, motion};
use gpui::{
    HighlightStyle, IntoElement, ParentElement, Styled, StyledText, Transformation, div, radians,
    svg,
};

use super::ThreadView;

/// How far the band's brightest letter goes toward the text's color: enough to read as light
/// passing, little enough to stay the signature's.
const SHINE: f32 = 0.6;

/// The mark before the verb: an asterisk turning a step at a time (a sixth of a turn per beat:
/// its six arms make it seamless), in `color` (the waiting line's signature, or the list's muted
/// text for a conversation at work).
pub(crate) fn mark(step: u32, moving: bool, color: gpui::Hsla) -> gpui::AnyElement {
    let turn = match moving {
        true => (step % motion::PULSE_STEPS) as f32 / motion::PULSE_STEPS as f32,
        false => 0.,
    };
    svg()
        .path(IconName::Asterisk.path())
        .size(IconSize::Sm.pixels())
        .flex_none()
        .text_color(color)
        .with_transformation(Transformation::rotate(radians(
            turn * std::f32::consts::PI / 3.,
        )))
        .into_any_element()
}

/// The verb, its letters lit as the shimmer passes, there and back (still: as it is).
pub(super) fn verb(text: &'static str, step: u32, moving: bool, theme: &Theme) -> gpui::AnyElement {
    let base = theme.signature_or(theme.text_muted);
    let words = StyledText::new(text);
    let words = match moving {
        false => words,
        true => {
            let at = shimmer_at(step as usize, text.chars().count());
            // A few highlights per frame, one per letter lit, collected by the text itself.
            let lit = text
                .char_indices()
                .enumerate()
                .filter_map(|(k, (from, c))| {
                    let light = shimmer(k, at);
                    (light > 0.).then(|| {
                        // Toward the text's color: lighter on the dark theme, deeper on the
                        // light one, the band seen on both.
                        let color = base.blend(theme.text.opacity(light * SHINE));
                        (
                            from..from + c.len_utf8(),
                            HighlightStyle {
                                color: Some(color),
                                ..Default::default()
                            },
                        )
                    })
                });
            words.with_highlights(lit)
        }
    };
    div()
        .text_scale(TextSize::Sm)
        .text_color(base)
        .child(words)
        .into_any_element()
}

impl ThreadView {
    /// The verb of the turn at work in the conversation shown: drawn for it once, by its
    /// conversation and the message it opened with, the same in every interface.
    pub(super) fn turn_verb(&self, cx: &gpui::App) -> Option<&'static str> {
        let id = self.id.as_deref()?;
        let t = self.model.read(cx).thread_of(self.id.as_deref())?;
        let (opener, _) = alpaa_engine::waiting::at_work(t.began, &t.roots)?;
        Some(alpaa_engine::waiting::verb(id, opener))
    }
}
