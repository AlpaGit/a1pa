//! The text scale the user picks (AGENTS.md §4: the five sizes stay five, they follow it
//! together). Every text size and its line height goes through `TextSize`, which reads it here;
//! line heights stay on the 4 px grid at every scale. Views that cache what text measured (the
//! thread's list) observe the `TextScale` global and measure again.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{App, Global};

/// The scales offered, in percent of the default.
pub const TEXT_SCALES: [u32; 4] = [90, 100, 110, 125];

/// The default scale, in percent.
pub const DEFAULT_TEXT_SCALE: u32 = 100;

static PERCENT: AtomicU32 = AtomicU32::new(DEFAULT_TEXT_SCALE);

/// The scale now, in percent; observed through GPUI as a global.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextScale(pub u32);

impl Global for TextScale {}

/// The nearest scale offered to `percent`: a value written by hand in the settings file lands
/// on one.
pub fn nearest_text_scale(percent: u32) -> u32 {
    TEXT_SCALES
        .into_iter()
        .min_by_key(|s| s.abs_diff(percent))
        .unwrap_or(DEFAULT_TEXT_SCALE)
}

/// The scale offered one step above `percent` (or below), staying at the largest (or the
/// smallest): the keys and the wheel step through the scales the settings offer, never between.
pub fn step_text_scale(percent: u32, up: bool) -> u32 {
    let now = nearest_text_scale(percent);
    let next = match up {
        true => TEXT_SCALES.into_iter().find(|&s| s > now),
        false => TEXT_SCALES.into_iter().rev().find(|&s| s < now),
    };
    next.unwrap_or(now)
}

/// Sets the text scale (in percent, brought to the nearest one offered); the windows draw again
/// and what observes `TextScale` measures again.
pub fn set_text_scale(percent: u32, cx: &mut App) {
    let percent = nearest_text_scale(percent);
    PERCENT.store(percent, Ordering::Relaxed);
    cx.set_global(TextScale(percent));
    cx.refresh_windows();
}

/// The text scale now, in percent.
pub fn text_scale() -> u32 {
    PERCENT.load(Ordering::Relaxed)
}

/// `px` at the scale `percent`.
pub(crate) fn scaled(px: f32, percent: u32) -> f32 {
    px * percent as f32 / 100.
}

/// A line height of `px` at the scale `percent`, on the 4 px grid.
pub(crate) fn scaled_line(px: f32, percent: u32) -> f32 {
    (scaled(px, percent) / 4.).round() * 4.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::TextSize;

    const ALL: [TextSize; 5] = [
        TextSize::Xs,
        TextSize::Sm,
        TextSize::Md,
        TextSize::Lg,
        TextSize::Xl,
    ];

    /// At every scale offered, the five sizes stay five and in order, each line height on the
    /// 4 px grid and taller than its text.
    #[test]
    fn every_scale_keeps_five_sizes_on_the_grid() {
        for percent in TEXT_SCALES {
            let sizes: Vec<f32> = ALL
                .iter()
                .map(|t| scaled(f32::from(t.base_size()), percent))
                .collect();
            assert!(
                sizes.windows(2).all(|w| w[0] < w[1]),
                "{percent}: {sizes:?}"
            );
            for t in ALL {
                let line = scaled_line(f32::from(t.base_line_height()), percent);
                let size = scaled(f32::from(t.base_size()), percent);
                assert_eq!(line % 4., 0., "{percent} {t:?}");
                assert!(line > size, "{percent} {t:?}: {line} for {size}");
            }
        }
        // The default is the base, to the pixel.
        assert_eq!(scaled(15., DEFAULT_TEXT_SCALE), 15.);
        assert_eq!(scaled_line(24., DEFAULT_TEXT_SCALE), 24.);
    }

    #[test]
    fn a_scale_written_by_hand_lands_on_one_offered() {
        assert_eq!(nearest_text_scale(100), 100);
        assert_eq!(nearest_text_scale(120), 125);
        assert_eq!(nearest_text_scale(10), 90);
        assert_eq!(nearest_text_scale(400), 125);
    }

    /// One scale offered at a time, up or down, and no further than the ends.
    #[test]
    fn steps_go_from_scale_to_scale_and_stop_at_the_ends() {
        assert_eq!(step_text_scale(100, true), 110);
        assert_eq!(step_text_scale(110, true), 125);
        assert_eq!(step_text_scale(125, true), 125);
        assert_eq!(step_text_scale(100, false), 90);
        assert_eq!(step_text_scale(90, false), 90);
        // From a value between two, the step starts from the nearest one offered.
        assert_eq!(step_text_scale(118, false), 110);
    }
}
