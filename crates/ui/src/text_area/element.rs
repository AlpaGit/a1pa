//! The element that measures, paints and hit-tests a `TextArea`.
//!
//! Its height follows the text: one row per visual line, from `min_lines` up to `max_lines`,
//! then the content scrolls. Measuring shapes the text at the width the layout offers; prepaint
//! reuses that shaping when the final width matches. A layout pass may offer more room than the
//! field gets: GPUI 0.2.2 sizes a flex column's item (the composer's card, its width capped)
//! from its content measured at the column's whole width, before the cap applies. A field that
//! asks for it (`TextArea::fit_painted_width`, the composer's) is measured in such a pass at the
//! width it was painted at, so the card's height counts every row it shows; a frame painted at a
//! new width asks for the next one, measured at it.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, CursorStyle, DispatchPhase, Element, ElementId,
    ElementInputHandler, Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, ScrollWheelEvent, SharedString, Style, TextAlign, TextRun, Window, WrappedLine, fill,
    point, px, relative, size,
};

use super::TextArea;
use super::layout::TextLayout;
use crate::theme::{ActiveTheme, radius, size as token_size};

/// Everything needed to shape the displayed text.
pub(crate) struct Shaping {
    pub text: SharedString,
    pub runs: Vec<TextRun>,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub placeholder: bool,
    pub min_lines: usize,
    pub max_lines: usize,
}

fn shape(window: &Window, shaping: &Shaping, width: Option<Pixels>) -> Vec<WrappedLine> {
    window
        .text_system()
        .shape_text(
            shaping.text.clone(),
            shaping.font_size,
            &shaping.runs,
            width,
            None,
        )
        .map(|lines| lines.into_vec())
        .unwrap_or_default()
}

fn visible_rows(lines: &[WrappedLine], shaping: &Shaping) -> usize {
    let rows: usize = lines
        .iter()
        .map(|line| line.wrap_boundaries().len() + 1)
        .sum();
    rows.clamp(
        shaping.min_lines.max(1),
        shaping.max_lines.max(shaping.min_lines.max(1)),
    )
}

type Measured = Rc<RefCell<Option<(Option<Pixels>, Vec<WrappedLine>)>>>;

/// A chip's height, in the text's size: a caret's (1.3) and a little more, inside its line.
const CHIP_HEIGHT: f32 = 1.4;

pub(crate) struct TextAreaElement {
    pub input: Entity<TextArea>,
}

pub(crate) struct LayoutState {
    shaping: Rc<Shaping>,
    measured: Measured,
}

pub(crate) struct Prepainted {
    layout: Rc<TextLayout>,
    origin: gpui::Point<Pixels>,
    selections: Vec<PaintQuad>,
    /// The pieces' chips, and where a click on one unfolds it.
    chips: Vec<(PaintQuad, Hitbox)>,
    caret: Option<PaintQuad>,
    hitbox: Hitbox,
}

impl IntoElement for TextAreaElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextAreaElement {
    type RequestLayoutState = LayoutState;
    type PrepaintState = Option<Prepainted>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let theme = cx.theme().clone();
        let shaping = Rc::new(self.input.read(cx).shaping(&theme));
        // The width it was painted at last: never more room than that in a pass that offers more
        // (a field that asks for it).
        let input = self.input.read(cx);
        let painted = input
            .fit_painted
            .then(|| input.last_bounds.map(|b| b.size.width))
            .flatten();
        let measured: Measured = Rc::default();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout_id = window.request_measured_layout(style, {
            // Shared: the measure runs later in the pass, the state keeps them for prepaint.
            let shaping = Rc::clone(&shaping);
            let measured = Rc::clone(&measured);
            move |known, available, window, _cx| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => {
                        Some(painted.map_or(width, |p| if p < width { p } else { width }))
                    }
                    _ => None,
                });
                let lines = shape(window, &shaping, width);
                let rows = visible_rows(&lines, &shaping);
                let natural = lines
                    .iter()
                    .map(|line| line.width())
                    .fold(px(0.), |a, b| if b > a { b } else { a });
                *measured.borrow_mut() = Some((width, lines));
                size(width.unwrap_or(natural), shaping.line_height * rows as f32)
            }
        });
        (layout_id, LayoutState { shaping, measured })
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.theme().clone();
        let shaping = &state.shaping;
        let lines = match state.measured.borrow_mut().take() {
            Some((Some(width), lines)) if width == bounds.size.width => lines,
            _ => shape(window, shaping, Some(bounds.size.width)),
        };
        // Its first frame, or a new width (the window resized): its rows may have been counted
        // at another width, so the next frame measures at this one. Once per width, never more.
        // (A refresh asked while drawing does nothing: asked as the next frame comes.)
        let input = self.input.read(cx);
        if input.fit_painted && input.last_bounds.map(|b| b.size.width) != Some(bounds.size.width) {
            window.on_next_frame(|window, _| window.refresh());
        }
        let layout = Rc::new(TextLayout::new(
            lines,
            shaping.line_height,
            shaping.placeholder,
        ));
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);

        let focused = self.input.read(cx).focus_handle.is_focused(window);
        let (scroll, selection, head) = self.input.update(cx, |input, cx| {
            input.sync_focus(focused, cx);
            input.clamp_scroll(&layout, bounds.size.height);
            // Shared: the field's keys and pointer read the layout drawn last.
            input.last_layout = Some(Rc::clone(&layout));
            input.last_bounds = Some(bounds);
            (
                input.scroll_y,
                input.buffer.selection(),
                input.buffer.head(),
            )
        });
        let origin = bounds.origin - point(px(0.), scroll);

        let selections = layout
            .selection_bounds(selection.clone())
            .into_iter()
            .map(|rect| {
                fill(
                    Bounds::new(rect.origin + origin, rect.size),
                    theme.selection,
                )
            })
            .collect();
        // A chip a little taller than a caret, centered on its line (`CHIP_HEIGHT` of the text's
        // size, so it follows the text scale): one object. A click anywhere on its row's height
        // reaches it.
        let chip_height = (shaping.font_size * CHIP_HEIGHT).min(shaping.line_height);
        let chip_top = (shaping.line_height - chip_height) / 2.;
        // A few per frame, one per piece row; most fields have none.
        let chips = self
            .input
            .read(cx)
            .buffer
            .pieces()
            .iter()
            .flat_map(|p| super::fold::chip_rects(&layout, p))
            .map(|rect| {
                let row = Bounds::new(rect.origin + origin, rect.size);
                let chip = Bounds::new(
                    row.origin + point(px(0.), chip_top),
                    size(row.size.width, chip_height),
                );
                let quad = fill(chip, theme.bg_active).corner_radii(radius::SM);
                (
                    quad,
                    window.insert_hitbox(row.intersect(&bounds), HitboxBehavior::Normal),
                )
            })
            .collect();
        let caret = selection.is_empty().then(|| {
            // A caret as tall as the glyphs, not the whole 1.6 line, centered on the line.
            let height = (shaping.font_size * 1.3).min(shaping.line_height);
            let position = layout.caret_position(head);
            let top = position.y + (shaping.line_height - height) / 2.;
            fill(
                Bounds::new(
                    origin + point(position.x, top),
                    size(token_size::CARET, height),
                ),
                theme.text,
            )
        });

        Some(Prepainted {
            layout,
            origin,
            selections,
            chips,
            caret,
            hitbox,
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        prepainted: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(prepainted) = prepainted.take() else {
            return;
        };
        let (focus_handle, caret_visible) = {
            let input = self.input.read(cx);
            (input.focus_handle.clone(), input.caret_visible)
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        window.set_cursor_style(CursorStyle::IBeam, &prepainted.hitbox);
        // A click on a chip unfolds it: the hand says so.
        for (_, hitbox) in &prepainted.chips {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        self.register_pointer(&prepainted.hitbox, window);

        let line_height = prepainted.layout.line_height;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (quad, _) in prepainted.chips {
                window.paint_quad(quad);
            }
            // The backgrounds the text's runs ask for (inline code), under the selection.
            let mut y = prepainted.origin.y;
            for line in &prepainted.layout.lines {
                line.paint_background(
                    point(prepainted.origin.x, y),
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
                y += line.size(line_height).height;
            }
            for quad in prepainted.selections {
                window.paint_quad(quad);
            }
            let mut y = prepainted.origin.y;
            for line in &prepainted.layout.lines {
                // A failed glyph raster leaves a gap; there is nothing better to do mid-frame.
                line.paint(
                    point(prepainted.origin.x, y),
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
                y += line.size(line_height).height;
            }
            if caret_visible
                && focus_handle.is_focused(window)
                && let Some(caret) = prepainted.caret
            {
                window.paint_quad(caret);
            }
        });
    }
}

impl TextAreaElement {
    /// Mouse handling lives here rather than on a div so that a drag keeps selecting after the
    /// pointer leaves the field.
    fn register_pointer(&self, hitbox: &Hitbox, window: &mut Window) {
        // The right button: the field's own menu, never the one of what holds it.
        window.on_mouse_event({
            let input = self.input.clone();
            let hitbox = hitbox.clone();
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Right
                    && hitbox.is_hovered(window)
                {
                    cx.stop_propagation();
                    input.update(cx, |input, cx| input.right_press(event, window, cx));
                }
            }
        });
        window.on_mouse_event({
            let input = self.input.clone();
            let hitbox = hitbox.clone();
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && hitbox.is_hovered(window)
                {
                    input.update(cx, |input, cx| input.mouse_down(event, window, cx));
                }
            }
        });
        window.on_mouse_event({
            let input = self.input.clone();
            move |event: &MouseMoveEvent, phase, _window, cx| {
                if phase != DispatchPhase::Bubble || !input.read(cx).is_selecting() {
                    return;
                }
                // A release outside the window never reaches us; the next move without the
                // button held ends the drag instead.
                if event.pressed_button == Some(MouseButton::Left) {
                    input.update(cx, |input, cx| input.mouse_drag(event.position, cx));
                } else {
                    input.update(cx, |input, _| input.mouse_up());
                }
            }
        });
        window.on_mouse_event({
            let input = self.input.clone();
            move |_: &MouseUpEvent, phase, _window, cx| {
                if phase == DispatchPhase::Bubble && input.read(cx).is_selecting() {
                    input.update(cx, |input, _| input.mouse_up());
                }
            }
        });
        window.on_mouse_event({
            let input = self.input.clone();
            let hitbox = hitbox.clone();
            move |event: &ScrollWheelEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
                    let scrolled = input.update(cx, |input, cx| input.scroll_by(event, cx));
                    if scrolled {
                        cx.stop_propagation();
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shaping(min: usize, max: usize) -> Shaping {
        Shaping {
            text: "".into(),
            runs: Vec::new(),
            font_size: px(15.),
            line_height: px(24.),
            placeholder: false,
            min_lines: min,
            max_lines: max,
        }
    }

    #[test]
    fn height_grows_from_min_to_max_lines() {
        let lines = vec![WrappedLine::default(); 20];
        assert_eq!(visible_rows(&lines, &shaping(1, 12)), 12);
        assert_eq!(visible_rows(&lines[..3], &shaping(1, 12)), 3);
        assert_eq!(visible_rows(&lines[..1], &shaping(2, 12)), 2);
        assert_eq!(visible_rows(&[], &shaping(0, 0)), 1);
    }
}
