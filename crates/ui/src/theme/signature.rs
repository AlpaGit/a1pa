//! The signature: a decorative color the user picks, beside the neutrals and the functional
//! accent (AGENTS.md §4). The app gives its value for each appearance (`set_signature`); the
//! views draw it on a few strokes and marks, never on an action, a state, a text that carries
//! meaning or a background. A change fades in over a moment, at once with reduced motion.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, Global, Hsla, Rgba, Task};

use super::{ActiveTheme, Appearance, GlobalTheme, Theme, motion};

/// The signature of each appearance; transparent: none (each place keeps its neutral look).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SignatureColors {
    pub dark: Hsla,
    pub light: Hsla,
}

impl SignatureColors {
    pub fn of(&self, appearance: Appearance) -> Hsla {
        match appearance {
            Appearance::Dark => self.dark,
            Appearance::Light => self.light,
        }
    }
}

impl Theme {
    /// This theme with `colors` as its signature, at once.
    pub fn with_signature(mut self, colors: SignatureColors) -> Theme {
        self.signature_colors = colors;
        self.signature = colors.of(self.appearance);
        self
    }

    /// The signature over `neutral` (an opaque color: the blend keeps its opacity): the place's
    /// own look when there is none, the signature when there is, a blend of both while it fades.
    pub fn signature_or(&self, neutral: Hsla) -> Hsla {
        neutral.blend(self.signature)
    }
}

/// The fade under way, dropped (so stopped) when another change comes.
struct Fade {
    _task: Option<Task<()>>,
}

impl Global for Fade {}

/// How often a fade draws: once a frame of a 60 Hz screen, a handful of times in all.
const FRAME: Duration = Duration::from_millis(16);

/// Gives every window `colors` as its signature, fading from the one shown over a moment.
pub fn set_signature(colors: SignatureColors, cx: &mut App) {
    let current = cx.theme().clone();
    if current.signature_colors == colors {
        return;
    }
    let from = current.signature;
    let theme = (*current).clone().with_signature(colors);
    let to = theme.signature;
    // Before any window shows (the start), there is nothing to fade from.
    let fade = !theme.reduce_motion && from != to && !cx.windows().is_empty();
    let shown = if fade {
        Theme {
            signature: from,
            ..theme
        }
    } else {
        theme
    };
    cx.set_global(GlobalTheme(Arc::new(shown)));
    cx.refresh_windows();
    if !fade {
        cx.set_global(Fade { _task: None });
        return;
    }
    let started = Instant::now();
    let task = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(FRAME).await;
            let t = (started.elapsed().as_secs_f32() / motion::BASE.as_secs_f32()).min(1.0);
            let step = cx.update(|cx| {
                let now = cx.theme().clone();
                // Another change since (an appearance, a signature) took over.
                if now.signature_colors != colors || now.signature_colors.of(now.appearance) != to {
                    return false;
                }
                let mut theme = (*now).clone();
                // The last step lands on the color itself, not on a rounding of it.
                theme.signature = if t >= 1.0 {
                    to
                } else {
                    mix(from, to, motion::ease_out(t))
                };
                cx.set_global(GlobalTheme(Arc::new(theme)));
                cx.refresh_windows();
                true
            });
            if t >= 1.0 || !matches!(step, Ok(true)) {
                break;
            }
        }
    });
    cx.set_global(Fade { _task: Some(task) });
}

/// Stops a fade under way (the appearance changed: its own signature shows at once).
pub(super) fn stop_fade(cx: &mut App) {
    if cx.has_global::<Fade>() {
        cx.set_global(Fade { _task: None });
    }
}

/// `from` moved toward `to` by `t`, in RGB. A side that is none takes the other's color at no
/// opacity: the signature fades in or out, never through black.
fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (mut a, mut b): (Rgba, Rgba) = (from.into(), to.into());
    if a.a == 0.0 {
        a = Rgba { a: 0.0, ..b };
    }
    if b.a == 0.0 {
        b = Rgba { a: 0.0, ..a };
    }
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_goes_from_one_signature_to_the_other() {
        let red: Hsla = gpui::rgb(0xe5243b).into();
        let blue: Hsla = gpui::rgb(0x4c8dff).into();
        let close = |a: Hsla, b: Hsla| {
            let (a, b) = (a.to_rgb(), b.to_rgb());
            (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() + (a.a - b.a).abs() < 0.01
        };
        assert!(close(mix(red, blue, 0.0), red));
        assert!(close(mix(red, blue, 1.0), blue));
        // From none, the color comes in at its own hue, only its opacity growing.
        let none = Hsla::transparent_black();
        let half = mix(none, red, 0.5).to_rgb();
        assert!((half.a - 0.5).abs() < 0.01);
        assert!(close(Hsla::from(Rgba { a: 1.0, ..half }), red));
        assert!(mix(red, none, 1.0).is_transparent());
    }

    #[test]
    fn none_leaves_each_place_its_own_look() {
        let theme = Theme::new(Appearance::Dark, "ui".into(), "mono".into());
        assert_eq!(
            theme.signature_or(theme.text),
            theme.text,
            "none by default"
        );
        let red: Hsla = gpui::rgb(0xe5243b).into();
        let blue: Hsla = gpui::rgb(0x1d4ed8).into();
        let signed = theme.with_signature(SignatureColors {
            dark: red,
            light: blue,
        });
        assert_eq!(signed.signature_or(signed.text), red);
        let light = Theme::new(Appearance::Light, "ui".into(), "mono".into())
            .with_signature(signed.signature_colors);
        assert_eq!(light.signature, blue);
    }
}
