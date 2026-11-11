//! A thin usage bar (0..1), with optional label and value slots above it.

use gpui::{
    AnyElement, App, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
    div, prelude::FluentBuilder, relative,
};

use crate::components::one_line::OneLine;
use crate::theme::{ActiveTheme, StyledExt, TextSize, radius, size, space};

/// Usage from 0 to 1. The fill turns to the danger color from `warn_at` (0.9 by default).
#[derive(IntoElement)]
pub struct Gauge {
    value: f32,
    warn_at: f32,
    width: Option<Pixels>,
    label: Option<SharedString>,
    value_label: Option<AnyElement>,
    /// A mark across the bar at this share (a window's even pace).
    mark: Option<f32>,
}

impl Gauge {
    pub fn new(value: f32) -> Self {
        Self {
            value: clamp_unit(value),
            warn_at: 0.9,
            width: None,
            label: None,
            value_label: None,
            mark: None,
        }
    }

    /// A thin mark across the bar at `at` (0..1): where the use would be at an even pace.
    pub fn mark(mut self, at: Option<f32>) -> Self {
        self.mark = at.map(clamp_unit);
        self
    }

    pub fn warn_at(mut self, threshold: f32) -> Self {
        self.warn_at = threshold;
        self
    }

    /// Fixed width, for gauges inside rows. Otherwise the gauge fills its parent.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// Text on the left above the bar, such as "5-hour window".
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Text on the right above the bar, such as "62 %".
    pub fn value_label(mut self, value: impl IntoElement) -> Self {
        self.value_label = Some(value.into_any_element());
        self
    }
}

/// NaN and out-of-range values become a valid fraction, so a bad usage report never breaks layout.
fn clamp_unit(value: f32) -> f32 {
    if value.is_nan() {
        0.
    } else {
        value.clamp(0., 1.)
    }
}

impl RenderOnce for Gauge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let fill = if self.value >= self.warn_at {
            theme.danger
        } else {
            theme.accent
        };
        let has_labels = self.label.is_some() || self.value_label.is_some();

        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .map(|this| match self.width {
                Some(width) => this.w(width).flex_none(),
                None => this.w_full(),
            })
            .when(has_labels, |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_muted)
                        .children(self.label.map(OneLine::new))
                        .children(self.value_label),
                )
            })
            // The fill is placed over the track once the track has its width: its share of it
            // holds whatever sizes the track (a fixed width, a stretched column, a flex row).
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(size::GAUGE)
                    .rounded(radius::FULL)
                    .bg(theme.bg_active)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(relative(self.value))
                            .rounded(radius::FULL)
                            .bg(fill),
                    )
                    .when_some(self.mark, |this, at| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(relative(at))
                                .w(size::HAIRLINE)
                                .bg(theme.text_muted),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_unit;

    #[test]
    fn values_are_clamped_to_a_fraction() {
        assert_eq!(clamp_unit(-0.5), 0.);
        assert_eq!(clamp_unit(1.7), 1.);
        assert_eq!(clamp_unit(f32::NAN), 0.);
        assert_eq!(clamp_unit(0.25), 0.25);
    }
}
