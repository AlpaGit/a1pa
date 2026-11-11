//! A formula drawn: set by `layout` with the widths the text system gives, then painted as its
//! text, its rules and its strokes, in the color of the text around it.

use std::rc::Rc;

use gpui::{
    App, Bounds, Element, ElementId, Font, FontStyle, FontWeight, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, PathBuilder, Pixels, Point, SharedString, Style,
    TextRun, Window, fill, point, px, size,
};

use super::layout::{Item, Laid, Measure, Shape, lay};
use super::{Delim, Face, Family, Node};

/// The families a formula is set in: its own, the interface's, the code's.
pub struct Fonts {
    pub math: SharedString,
    pub ui: SharedString,
    pub mono: SharedString,
}

impl Fonts {
    fn font(&self, face: Face) -> Font {
        let family = match face.family {
            Family::Math => &self.math,
            Family::Sans => &self.ui,
            Family::Mono => &self.mono,
        };
        // A share of the family's name.
        let mut font = gpui::font(family.clone());
        if face.bold {
            font.weight = FontWeight::BOLD;
        }
        if face.italic {
            font.style = FontStyle::Italic;
        }
        font
    }
}

/// A formula, set on its own lines (a display) or in a line, in the text's size and color.
pub struct Formula {
    nodes: Rc<[Node]>,
    display: bool,
    fonts: Fonts,
    color: Hsla,
}

impl Formula {
    pub fn new(nodes: Rc<[Node]>, display: bool, fonts: Fonts, color: Hsla) -> Formula {
        Formula {
            nodes,
            display,
            fonts,
            color,
        }
    }
}

/// The text system's widths, for the layout.
struct Widths<'a> {
    window: &'a Window,
    fonts: &'a Fonts,
}

impl Measure for Widths<'_> {
    fn width(&mut self, text: &str, face: Face, size: f32) -> f32 {
        let run = TextRun {
            len: text.len(),
            font: self.fonts.font(face),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Owned for the text system, which keeps its lines by their text (a few short runs).
        let text = SharedString::from(text.to_string());
        f32::from(
            self.window
                .text_system()
                .shape_line(text, px(size), &[run], None)
                .width,
        )
    }
}

impl IntoElement for Formula {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Formula {
    type RequestLayoutState = Laid;
    type PrepaintState = ();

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
    ) -> (LayoutId, Laid) {
        let text = window.text_style();
        let font_size = f32::from(text.font_size.to_pixels(window.rem_size()));
        let mut widths = Widths {
            window,
            fonts: &self.fonts,
        };
        let laid = lay(&self.nodes, font_size, self.display, &mut widths);
        let mut style = Style::default();
        style.size.width = px(laid.width.ceil()).into();
        style.size.height = px((laid.ascent + laid.descent).ceil()).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), laid)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _laid: &mut Laid,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Laid,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let origin = bounds.origin;
        let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(laid.ascent + y));
        for item in &laid.items {
            match item {
                Item::Text {
                    x,
                    y,
                    text,
                    face,
                    size: font_size,
                } => {
                    let run = TextRun {
                        len: text.len(),
                        font: self.fonts.font(*face),
                        color: self.color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    // Owned for the text system, as when measured (its line cache keeps it).
                    let line = window.text_system().shape_line(
                        SharedString::from(text.clone()),
                        px(*font_size),
                        &[run],
                        None,
                    );
                    let (ascent, descent) = (line.ascent, line.descent);
                    // The line's box from its top: its baseline lands on the item's.
                    let top = at(*x, *y) - point(px(0.), ascent);
                    let _ = line.paint(top, ascent + descent, window, cx);
                }
                Item::Rule { x, y, w, h } => {
                    let bounds = Bounds::new(at(*x, *y), size(px(*w), px(*h)));
                    window.paint_quad(fill(bounds, self.color));
                }
                Item::Shape {
                    shape,
                    x,
                    y,
                    w,
                    h,
                    stroke,
                } => {
                    let from = at(*x, *y);
                    if let Some(path) = stroked(*shape, from, *w, *h, *stroke) {
                        window.paint_path(path, self.color);
                    }
                }
            }
        }
    }
}

/// A shape's strokes in the box from `from`, `w` wide and `h` tall; `None` if it cannot be built.
fn stroked(
    shape: Shape,
    from: Point<Pixels>,
    w: f32,
    h: f32,
    stroke: f32,
) -> Option<gpui::Path<Pixels>> {
    let p = |fx: f32, fy: f32| point(from.x + px(fx), from.y + px(fy));
    let mut b = PathBuilder::stroke(px(stroke));
    // Mirrored for a closing delimiter: x measured from the right.
    let side = |open: bool, fx: f32| if open { fx } else { w - fx };
    match shape {
        Shape::Delim(Delim::Paren(open)) => {
            let (top, bottom) = (stroke, h - stroke);
            b.move_to(p(side(open, 0.78 * w), top));
            b.cubic_bezier_to(
                p(side(open, 0.78 * w), bottom),
                p(side(open, 0.12 * w), top + 0.22 * h),
                p(side(open, 0.12 * w), bottom - 0.22 * h),
            );
        }
        Shape::Delim(Delim::Bracket(open)) => {
            b.move_to(p(side(open, 0.78 * w), stroke / 2.0));
            b.line_to(p(side(open, 0.32 * w), stroke / 2.0));
            b.line_to(p(side(open, 0.32 * w), h - stroke / 2.0));
            b.line_to(p(side(open, 0.78 * w), h - stroke / 2.0));
        }
        Shape::Delim(Delim::Brace(open)) => {
            let (r, m, l) = (
                side(open, 0.8 * w),
                side(open, 0.5 * w),
                side(open, 0.18 * w),
            );
            let mid = h / 2.0;
            b.move_to(p(r, stroke / 2.0));
            b.cubic_bezier_to(p(m, 0.16 * h), p(m, stroke / 2.0), p(m, 0.05 * h));
            b.line_to(p(m, mid - 0.12 * h));
            b.cubic_bezier_to(p(l, mid), p(m, mid - 0.03 * h), p(l + (m - l) * 0.3, mid));
            b.cubic_bezier_to(
                p(m, mid + 0.12 * h),
                p(l + (m - l) * 0.3, mid),
                p(m, mid + 0.03 * h),
            );
            b.line_to(p(m, h - 0.16 * h));
            b.cubic_bezier_to(
                p(r, h - stroke / 2.0),
                p(m, h - 0.05 * h),
                p(m, h - stroke / 2.0),
            );
        }
        Shape::Delim(Delim::Angle(open)) => {
            b.move_to(p(side(open, 0.78 * w), 0.0));
            b.line_to(p(side(open, 0.25 * w), h / 2.0));
            b.line_to(p(side(open, 0.78 * w), h));
        }
        Shape::Delim(Delim::Floor(open)) => {
            b.move_to(p(side(open, 0.35 * w), 0.0));
            b.line_to(p(side(open, 0.35 * w), h - stroke / 2.0));
            b.line_to(p(side(open, 0.8 * w), h - stroke / 2.0));
        }
        Shape::Delim(Delim::Ceil(open)) => {
            b.move_to(p(side(open, 0.35 * w), h));
            b.line_to(p(side(open, 0.35 * w), stroke / 2.0));
            b.line_to(p(side(open, 0.8 * w), stroke / 2.0));
        }
        Shape::Delim(Delim::Bar) => {
            b.move_to(p(0.5 * w, 0.0));
            b.line_to(p(0.5 * w, h));
        }
        Shape::Delim(Delim::DoubleBar) => {
            b.move_to(p(0.35 * w, 0.0));
            b.line_to(p(0.35 * w, h));
            b.move_to(p(0.65 * w, 0.0));
            b.line_to(p(0.65 * w, h));
        }
        Shape::Delim(Delim::Slash) => {
            b.move_to(p(0.85 * w, 0.0));
            b.line_to(p(0.15 * w, h));
        }
        Shape::Delim(Delim::Nothing) => return None,
        Shape::Radical => {
            b.move_to(p(0.0, 0.6 * h));
            b.line_to(p(0.2 * w, 0.52 * h));
            b.line_to(p(0.52 * w, h - stroke / 2.0));
            b.line_to(p(w, stroke / 2.0));
        }
        Shape::Brace(over) => {
            // Drawn over; under, upside down.
            let y = |fy: f32| if over { fy } else { h - fy };
            let mid = w / 2.0;
            b.move_to(p(0.0, y(h)));
            b.cubic_bezier_to(
                p(0.12 * h + h, y(h * 0.45)),
                p(0.0, y(0.45 * h)),
                p(h * 0.6, y(0.45 * h)),
            );
            b.line_to(p(mid - h, y(0.45 * h)));
            b.cubic_bezier_to(
                p(mid, y(0.0)),
                p(mid - 0.4 * h, y(0.45 * h)),
                p(mid, y(0.2 * h)),
            );
            b.cubic_bezier_to(
                p(mid + h, y(0.45 * h)),
                p(mid, y(0.2 * h)),
                p(mid + 0.4 * h, y(0.45 * h)),
            );
            b.line_to(p(w - h - 0.12 * h, y(0.45 * h)));
            b.cubic_bezier_to(p(w, y(h)), p(w - 0.6 * h, y(0.45 * h)), p(w, y(0.45 * h)));
        }
        Shape::Arrow => {
            let head = 0.6 * h;
            b.move_to(p(0.0, h / 2.0));
            b.line_to(p(w, h / 2.0));
            b.move_to(p(w - head, 0.0));
            b.line_to(p(w, h / 2.0));
            b.line_to(p(w - head, h));
        }
        Shape::Frame => {
            let s = stroke / 2.0;
            b.add_polygon(&[p(s, s), p(w - s, s), p(w - s, h - s), p(s, h - s)], true);
        }
    }
    b.build().ok()
}
