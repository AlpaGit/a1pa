//! Appearance-independent design tokens: spacing, type scale, radii, sizes and motion.
//!
//! Views never write a raw pixel value or duration: they pick one of these (AGENTS.md §4).

use std::time::Duration;

use gpui::{Pixels, Styled, px};

/// Spacing scale. Every gap, padding and margin comes from here: multiples of 4 px only.
/// The suffix is the multiple of 4 (`S4` is 16 px), like Tailwind's spacing scale.
pub mod space {
    use gpui::{Pixels, px};

    pub const S1: Pixels = px(4.);
    pub const S2: Pixels = px(8.);
    pub const S3: Pixels = px(12.);
    pub const S4: Pixels = px(16.);
    pub const S6: Pixels = px(24.);
    pub const S8: Pixels = px(32.);
    pub const S12: Pixels = px(48.);
    pub const S16: Pixels = px(64.);
}

/// Corner radii, applied by kind of element: controls use `SM`, floating and embedded surfaces
/// (popovers, toasts, code blocks) use `MD`, large containers (composer, dialogs) use `LG`.
pub mod radius {
    use gpui::{Pixels, px};

    pub const SM: Pixels = px(6.);
    pub const MD: Pixels = px(10.);
    pub const LG: Pixels = px(16.);
    /// Pills and circles (the send button, gauge bars).
    pub const FULL: Pixels = px(9999.);
    /// Data marks: a cell of a grid, the end of a bar (a few pixels wide: a control's radius
    /// would round them into dots).
    pub const MARK: Pixels = px(2.);
    /// The free end of a chart's bar, square at its baseline.
    pub const BAR: Pixels = px(4.);
}

/// Fixed element sizes. These are dimensions, not spacing, so they may leave the 4 px grid when a
/// hairline or a caret needs it.
pub mod size {
    use gpui::{Pixels, px};

    /// Height of small controls; also the minimum hit target (AGENTS.md §4).
    pub const CONTROL_SM: Pixels = px(28.);
    /// Height of regular controls.
    pub const CONTROL_MD: Pixels = px(32.);
    pub const HIT_MIN: Pixels = CONTROL_SM;
    pub const ICON_XS: Pixels = px(10.);
    pub const ICON_SM: Pixels = px(14.);
    pub const ICON_MD: Pixels = px(16.);
    pub const ICON_LG: Pixels = px(20.);
    pub const HAIRLINE: Pixels = px(1.);
    /// A slider: its pill track, a stop's tiny dot along it, and the knob of the stop taken,
    /// a little taller than the track.
    pub const SLIDER_TRACK: Pixels = px(24.);
    pub const SLIDER_DOT: Pixels = px(4.);
    pub const SLIDER_KNOB: Pixels = px(28.);
    /// A switch: its pill track, and the round knob inside it, smaller while off (inside the
    /// track's outline).
    pub const SWITCH_W: Pixels = px(36.);
    pub const SWITCH_H: Pixels = px(20.);
    pub const SWITCH_KNOB: Pixels = px(16.);
    pub const SWITCH_KNOB_OFF: Pixels = px(12.);
    /// Width of the focus ring and of the text caret.
    pub const RING: Pixels = px(2.);
    pub const CARET: Pixels = px(2.);
    /// Gap between an element and its focus ring.
    pub const RING_GAP: Pixels = px(1.);
    /// Height of a usage gauge bar.
    pub const GAUGE: Pixels = px(4.);
    /// Width of a scrollbar thumb, and its width under the pointer.
    pub const SCROLLBAR: Pixels = px(4.);
    pub const SCROLLBAR_WIDE: Pixels = px(8.);
    /// Height of a keyboard shortcut chip.
    pub const KBD: Pixels = px(20.);
    /// Maximum width of the reading column (AGENTS.md §4: ~720 to 760 px).
    pub const READING_WIDTH: Pixels = px(736.);
    /// Default width of a menu.
    pub const MENU_WIDTH: Pixels = px(240.);
    /// Height of a one-line toast, and the widest it goes (a longer line wraps).
    pub const TOAST_HEIGHT: Pixels = px(44.);
    pub const TOAST_WIDTH: Pixels = px(400.);
    /// The narrowest a toast's line goes beside its actions: narrower, they go under it.
    pub const TOAST_LINE_MIN: Pixels = px(120.);
    /// Narrowest column of a Markdown table before it scrolls sideways.
    pub const TABLE_CELL_MIN: Pixels = px(96.);

    /// The window's frame: conversation list, title bar, the bar at the foot of the list.
    pub const SIDEBAR: Pixels = px(264.);
    /// The narrowest and the widest the list is dragged to (its width kept in the settings).
    pub const SIDEBAR_MIN: Pixels = px(200.);
    pub const SIDEBAR_MAX: Pixels = px(480.);
    pub const TITLEBAR: Pixels = px(44.);
    pub const SIDEBAR_FOOT: Pixels = px(52.);
    /// A window button (minimize, maximize, close): the platform's own width on Windows.
    pub const WINDOW_BUTTON: Pixels = px(46.);
    /// A row of a list: palette entries, picker models.
    pub const ROW: Pixels = px(36.);
    /// A row of the conversation list, denser: its projects, conversations, sections (still a
    /// target above 28 px, AGENTS.md §4).
    pub const SIDE_ROW: Pixels = px(32.);
    /// The hover card of a conversation of the list.
    pub const SIDE_CARD: Pixels = px(288.);
    /// Widest user message bubble, so a long one still reads as a reply-sized block.
    pub const BUBBLE: Pixels = px(560.);
    /// Floating surfaces: the model picker, the command palette and its distance from the top.
    pub const PICKER_WIDTH: Pixels = px(320.);
    /// The model's panel: compact, its level, its model and its slider.
    pub const PANEL_WIDTH: Pixels = px(300.);
    pub const PALETTE_WIDTH: Pixels = px(560.);
    pub const PALETTE_HEIGHT: Pixels = px(480.);
    pub const PALETTE_TOP: Pixels = px(96.);
    /// Pages narrower than the reading column: settings; the title being renamed.
    pub const PAGE_NARROW: Pixels = px(640.);
    /// The index of the settings' sections, beside the page.
    pub const PAGE_INDEX: Pixels = px(176.);
    pub const TITLE_FIELD: Pixels = px(480.);
    /// A line reserved under the composer for its state, so nothing moves when it shows.
    pub const STATUS_LINE: Pixels = px(20.);
    /// Height of a one-line state: the waiting line of a turn, its mark, verb and timer.
    pub const LIVE_LINE: Pixels = px(24.);
    /// Dots: the reply being written, a conversation at work.
    pub const DOT: Pixels = px(8.);
    pub const DOT_SM: Pixels = px(4.);
    /// A color to pick, inside its hit target; the field for a color of one's own.
    pub const SWATCH: Pixels = px(20.);
    pub const COLOR_FIELD: Pixels = px(120.);
    /// A file joined to the draft, above the field: an image's square, a file's height.
    pub const CHIP: Pixels = px(56.);
    /// The widest a file's chip goes, its name cut past it.
    pub const CHIP_FILE: Pixels = px(200.);
    /// An image of a sent message, in the thread: its square.
    pub const PICTURE: Pixels = px(160.);
    /// An image an agent showed (`show_image`), alone: the widest and the tallest it is drawn,
    /// its proportions kept.
    pub const SHOWN_WIDE: Pixels = px(480.);
    pub const SHOWN_HIGH: Pixels = px(360.);
    /// Several shown together: each this tall, in a row that wraps.
    pub const SHOWN_ROW: Pixels = px(120.);
    /// The signature's mark beside the open conversation: this tall, `RING` wide.
    pub const ROW_MARK: Pixels = px(16.);
    /// A panel beside the conversation: the git panel.
    pub const SIDE_PANEL: Pixels = px(320.);
    /// A list unfolded in a side panel (what is left to do) at most: past it, it scrolls, and
    /// what is under it stays in view.
    pub const UNFOLDED_LIST: Pixels = px(240.);
    /// The least a pane of the conversations side by side keeps: its composer's row whole, its
    /// thread readable. Below, the panes become tabs.
    pub const PANE_MIN_W: Pixels = px(360.);
    pub const PANE_MIN_H: Pixels = px(320.);
    /// A composer's card narrower than this (a narrow window with its list open) leaves the
    /// model's effort out of its button and the mode's button out of its row (its keys and the
    /// palette still open its menu): the model's name keeps the room.
    pub const COMPOSER_NARROW: Pixels = px(400.);
    /// The pairing screen's QR code, its quiet margin included: large enough for a phone's
    /// camera at arm's length, small enough for the smallest window.
    pub const QR_CODE: Pixels = px(240.);
    /// Below this window width the conversation list folds away by itself.
    pub const NARROW_WINDOW: Pixels = px(760.);
    /// The smallest window that still holds a conversation and its composer.
    pub const WINDOW_MIN_W: Pixels = px(560.);
    pub const WINDOW_MIN_H: Pixels = px(420.);
    /// The air between two data marks that touch (a grid's cells, a bar's parts, two bars): the
    /// background shows between them instead of a stroke.
    pub const MARK_GAP: Pixels = px(2.);
    /// A cell of the year's grid at its largest: 53 weeks fill the settings' column.
    pub const GRID_CELL: Pixels = px(10.);
    /// The chart of a period: its plot's height, and a bar at its widest.
    pub const CHART: Pixels = px(120.);
    pub const BAR_MAX: Pixels = px(24.);
    /// The column of a conversation's agents' time in the Analytics' ranking: its longest bar.
    pub const TIME_BAR: Pixels = px(96.);
    /// Columns of right-aligned figures on Analytics at 100% text scale: token counts (`12,4 M`)
    /// and costs (`1 234,56 $`, `< 0,01 $`, `sans prix`), scaled with `text_scale()`.
    pub const TOKENS_COL: Pixels = px(68.);
    pub const FIGURE_COL: Pixels = px(92.);
    /// The dictation's level meter: each bar's width, and the loudest bar's height.
    pub const METER_BAR: Pixels = px(2.);
    pub const METER: Pixels = px(12.);
    /// A small live curve (the machine's, at the foot of the list): its height, its line.
    pub const SPARK: Pixels = px(20.);
    pub const SPARK_LINE: Pixels = px(1.5);
}

/// Opacities with a meaning, shared by every control.
pub mod opacity {
    /// A control that cannot act now: still readable, plainly asleep.
    pub const DISABLED: f32 = 0.4;
}

/// Motion durations (AGENTS.md §4: 120 to 200 ms, ease-out, never above 300 ms).
pub mod motion {
    use std::time::Duration;

    pub const FAST: Duration = Duration::from_millis(120);
    pub const BASE: Duration = Duration::from_millis(160);
    pub const SLOW: Duration = Duration::from_millis(200);
    /// One beat of a "still at work" pulse, repeated. Not a transition: the 300 ms ceiling is
    /// for changes of state, and reduced motion replaces it with a still mark.
    pub const PULSE: Duration = Duration::from_millis(1200);
    /// A pulse moves in steps, not at every frame: it asks for a frame this many times a beat,
    /// never for each vsync of a long turn.
    pub const PULSE_STEPS: u32 = 8;

    /// The pulse's clock, one for the whole app: every mark that pulses (the waiting line, the
    /// list's) reads its step here and wakes at the same moments (`until_pulse_step`), so what
    /// moves at once is drawn in one frame, never one frame per timer.
    pub fn pulse_step() -> u32 {
        let (step, _) = pulse_clock();
        step
    }

    /// How long until the pulse's next step.
    pub fn until_pulse_step() -> Duration {
        let (_, until) = pulse_clock();
        until
    }

    /// How long until the pulse's next step that is a multiple of `of`: what changes less often
    /// than the marks move wakes with one of their steps, in the frame they draw anyway.
    pub fn until_pulse_multiple(of: u32) -> Duration {
        let (step, until) = pulse_clock();
        let of = of.max(1);
        until + pulse_steps(of - 1 - step % of)
    }

    /// The time of `n` steps of the pulse.
    pub fn pulse_steps(n: u32) -> Duration {
        PULSE / PULSE_STEPS * n
    }

    fn pulse_clock() -> (u32, Duration) {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let step = (PULSE / PULSE_STEPS).as_millis().max(1);
        let ms = START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis();
        // Wraps after years: the marks read it modulo their own cycle.
        let at = (ms / step) as u32;
        (at, Duration::from_millis((step - ms % step) as u64))
    }

    /// Cubic ease-out: fast start, gentle landing.
    pub fn ease_out(t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        1. - (1. - t).powi(3)
    }
}

/// The type scale: five sizes for the whole app (AGENTS.md §4). Hierarchy goes through weight and
/// color before size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextSize {
    /// 12 px: captions, shortcut chips, tooltips, gauge labels.
    Xs,
    /// 13 px: secondary UI text and code.
    Sm,
    /// 14 px: default UI text, buttons, menus.
    #[default]
    Md,
    /// 15 px: message body (line height 1.6).
    Lg,
    /// 20 px: titles and first-level headings.
    Xl,
}

impl TextSize {
    /// The size at the scale the user picked (`scale`).
    pub fn size(self) -> Pixels {
        px(super::scale::scaled(
            f32::from(self.base_size()),
            super::scale::text_scale(),
        ))
    }

    /// The line height at the scale the user picked, on the 4 px grid.
    pub fn line_height(self) -> Pixels {
        px(super::scale::scaled_line(
            f32::from(self.base_line_height()),
            super::scale::text_scale(),
        ))
    }

    /// The size at the default scale.
    pub const fn base_size(self) -> Pixels {
        match self {
            TextSize::Xs => px(12.),
            TextSize::Sm => px(13.),
            TextSize::Md => px(14.),
            TextSize::Lg => px(15.),
            TextSize::Xl => px(20.),
        }
    }

    /// Line heights stay on the 4 px grid so stacked text lines up with everything else.
    pub const fn base_line_height(self) -> Pixels {
        match self {
            TextSize::Xs => px(16.),
            TextSize::Sm => px(20.),
            TextSize::Md => px(20.),
            TextSize::Lg => px(24.),
            TextSize::Xl => px(28.),
        }
    }
}

/// Styling shortcuts that apply tokens as a unit.
pub trait StyledExt: Styled + Sized {
    /// Sets the font size and its paired line height.
    fn text_scale(self, scale: TextSize) -> Self {
        self.text_size(scale.size())
            .line_height(scale.line_height())
    }
}

impl<E: Styled> StyledExt for E {}

/// Returns `duration`, or `None` when motion is reduced and the animation must be skipped.
pub fn animation_duration(duration: Duration, reduce_motion: bool) -> Option<Duration> {
    (!reduce_motion).then_some(duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_is_on_the_4px_grid() {
        for value in [
            space::S1,
            space::S2,
            space::S3,
            space::S4,
            space::S6,
            space::S8,
            space::S12,
            space::S16,
        ] {
            let v = f32::from(value);
            assert_eq!(v % 4., 0., "{v} is not a multiple of 4");
        }
    }

    #[test]
    fn line_heights_are_on_the_4px_grid() {
        for scale in [
            TextSize::Xs,
            TextSize::Sm,
            TextSize::Md,
            TextSize::Lg,
            TextSize::Xl,
        ] {
            assert_eq!(f32::from(scale.line_height()) % 4., 0.);
            assert!(scale.line_height() > scale.size());
        }
    }

    #[test]
    fn ease_out_is_monotonic_and_bounded() {
        let mut last = 0.;
        for i in 0..=20 {
            let v = motion::ease_out(i as f32 / 20.);
            assert!(v >= last && (0. ..=1.).contains(&v));
            last = v;
        }
        assert_eq!(motion::ease_out(1.), 1.);
    }

    /// The pulse asks for a frame a few times a second, not at every vsync.
    #[test]
    fn the_pulse_moves_in_a_few_steps() {
        let step = motion::PULSE / motion::PULSE_STEPS;
        assert!(step.as_millis() >= 100, "{step:?} a step");
    }
}
