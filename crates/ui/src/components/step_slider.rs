//! A slider with stops: one per choice, least first (the model's effort levels). A pill track,
//! filled up to the knob (in the color its owner gives), a tiny dot at each stop on either side,
//! and a plain round knob a little taller than the track, flat (AGENTS.md §4: no shadow on what
//! does not float). Pressing on it takes the stop nearest the pointer, and dragging from there
//! takes each stop it passes, inside the slider or past either end; each stop is told once. The
//! keys belong to whoever holds it (its panel's arrows): it takes no focus itself. Nothing in it
//! moves but the knob and the end of the fill.

use std::rc::Rc;

use gpui::{
    App, Bounds, DispatchPhase, ElementId, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, size as gsize,
};

use crate::components::tooltip::Tooltip;
use crate::theme::{ActiveTheme, size};

/// What a slider calls with the stop taken (from 0).
type OnChange = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A press being dragged, and the stop last told while it is.
#[derive(Clone, Copy, Default)]
struct Drag {
    held: bool,
    told: Option<usize>,
}

#[derive(IntoElement)]
pub struct StepSlider {
    id: ElementId,
    /// Each stop's name, least first: its tooltip and its count.
    names: Vec<SharedString>,
    value: usize,
    /// The track's fill up to the knob; the text's color when none is given.
    fill: Option<Hsla>,
    on_change: Option<OnChange>,
}

impl StepSlider {
    pub fn new(id: impl Into<ElementId>, names: Vec<SharedString>, value: usize) -> Self {
        Self {
            id: id.into(),
            names,
            value,
            fill: None,
            on_change: None,
        }
    }

    /// The color of the track up to the knob.
    pub fn fill(mut self, color: Hsla) -> Self {
        self.fill = Some(color);
        self
    }

    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// The stop nearest `x` on a slider laid out in `bounds` with `n` stops: each stop sits at the
/// middle of its own cell of `cell` wide, the first at the left end, the last at the right.
pub fn stop_at(x: Pixels, bounds: Bounds<Pixels>, n: usize, cell: Pixels) -> usize {
    if n < 2 {
        return 0;
    }
    let span = (bounds.size.width - cell).max(gpui::px(1.));
    let from = (x - bounds.origin.x - cell / 2.).clamp(gpui::px(0.), span);
    let k = (from / span * (n - 1) as f32).round();
    (k as usize).min(n - 1)
}

impl RenderOnce for StepSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Copied: the theme's colors, read while `cx` is lent to the stops' listeners.
        let theme = cx.theme().clone();
        let n = self.names.len();
        // The drag, kept across frames under the slider's id (its id copied into the key, which
        // owns it).
        let drag = window.use_keyed_state(
            ElementId::NamedChild(Box::new(self.id.clone()), "drag".into()),
            cx,
            |_, _| Drag::default(),
        );
        // Each stop sits in a cell as wide as the knob: the knob at either end stays inside the
        // track's rounded caps.
        let cell = size::SLIDER_KNOB;
        let on_change = self.on_change;
        let fill = self.fill.unwrap_or(theme.text);
        let track = theme.bg_active;
        let value = self.value;
        // A stop's dot: over the fill, the raised surface showing through; past it, faint text.
        let dot_on_fill = theme.bg_raised.opacity(0.6);
        let dot_on_track = theme.text_faint.opacity(0.7);
        let (knob, edge) = (theme.knob, theme.knob_edge);
        let mut row = div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(cell)
            .cursor_pointer()
            // The track and its fill, painted where the slider is laid out: the fill ends at
            // the knob's middle, a length only known then.
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let top = bounds.origin.y + (bounds.size.height - size::SLIDER_TRACK) / 2.;
                        let round = size::SLIDER_TRACK / 2.;
                        let whole = Bounds::new(
                            point(bounds.origin.x, top),
                            gsize(bounds.size.width, size::SLIDER_TRACK),
                        );
                        window.paint_quad(gpui::fill(whole, track).corner_radii(round));
                        let span = (bounds.size.width - cell).max(gpui::px(0.));
                        let at = if n < 2 {
                            cell / 2.
                        } else {
                            cell / 2. + span * (value as f32 / (n - 1) as f32)
                        };
                        let filled =
                            Bounds::new(point(bounds.origin.x, top), gsize(at, size::SLIDER_TRACK));
                        window.paint_quad(gpui::fill(filled, fill).corner_radii(round));
                    },
                )
                .absolute()
                .size_full(),
            );
        for (k, name) in self.names.into_iter().enumerate() {
            let mark = if k == value {
                div()
                    .size(size::SLIDER_KNOB)
                    .rounded_full()
                    .bg(knob)
                    .border_1()
                    .border_color(edge)
            } else {
                div()
                    .size(size::SLIDER_DOT)
                    .rounded_full()
                    .bg(if k < value { dot_on_fill } else { dot_on_track })
            };
            row = row.child(
                div()
                    .id(("stop", k))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(cell)
                    .child(mark)
                    .tooltip(Tooltip::text(name)),
            );
        }
        // A press on the slider, then its drag anywhere in the window: the stop nearest the
        // pointer, told once each time it changes.
        row.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(change) = on_change else {
                        return;
                    };
                    // Shared: the press and the drag call the same handler; the three listeners
                    // share the drag's state (a handle).
                    let (down_change, down_drag) = (Rc::clone(&change), drag.clone());
                    window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && ev.button == MouseButton::Left
                            && bounds.contains(&ev.position)
                        {
                            let k = stop_at(ev.position.x, bounds, n, cell);
                            down_drag.update(cx, |d, _| {
                                *d = Drag {
                                    held: true,
                                    told: Some(k),
                                }
                            });
                            down_change(k, window, cx);
                        }
                    });
                    let move_drag = drag.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        let now = *move_drag.read(cx);
                        if phase != DispatchPhase::Bubble || !now.held {
                            return;
                        }
                        if ev.pressed_button != Some(MouseButton::Left) {
                            move_drag.update(cx, |d, _| *d = Drag::default());
                            return;
                        }
                        let k = stop_at(ev.position.x, bounds, n, cell);
                        if now.told != Some(k) {
                            move_drag.update(cx, |d, _| d.told = Some(k));
                            change(k, window, cx);
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble && drag.read(cx).held {
                            drag.update(cx, |d, _| *d = Drag::default());
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    /// The ends take the first and last stops, past them too; between, the nearest one.
    #[test]
    fn the_pointer_takes_the_nearest_stop() {
        let b = Bounds::new(point(px(100.), px(0.)), size(px(228.), px(28.)));
        // Five stops, 28 px cells: their middles at 114, 164, 214, 264, 314.
        assert_eq!(stop_at(px(0.), b, 5, px(28.)), 0);
        assert_eq!(stop_at(px(114.), b, 5, px(28.)), 0);
        assert_eq!(stop_at(px(180.), b, 5, px(28.)), 1);
        assert_eq!(stop_at(px(195.), b, 5, px(28.)), 2);
        assert_eq!(stop_at(px(314.), b, 5, px(28.)), 4);
        assert_eq!(stop_at(px(900.), b, 5, px(28.)), 4);
        assert_eq!(stop_at(px(200.), b, 1, px(28.)), 0);
    }
}
