//! A flowchart drawn: laid out (`layout`) with the widths the text system gives, then painted in
//! the theme's colors: nodes on a raised surface with a faint outline, edges in the muted text
//! color, labels on the panel's color.

use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, PathBuilder, Pixels, Point, SharedString, Style, TextRun, Window, fill,
    point, px, quad, size,
};

use super::layout::{Drawn, Measure, Path, Placed, lay};
use super::{Flowchart, Head, Line, NodeShape};

/// The colors a diagram is drawn in, all theme tokens.
#[derive(Clone, Copy)]
pub struct Colors {
    pub text: Hsla,
    pub line: Hsla,
    pub outline: Hsla,
    pub node: Hsla,
    /// Behind an edge's label: the panel's own color.
    pub panel: Hsla,
}

/// A flowchart, at the size of the text around it.
pub struct DiagramView {
    chart: Rc<Flowchart>,
    family: SharedString,
    colors: Colors,
}

impl DiagramView {
    pub fn new(chart: Rc<Flowchart>, family: SharedString, colors: Colors) -> DiagramView {
        DiagramView {
            chart,
            family,
            colors,
        }
    }

    fn run(&self, len: usize, color: Hsla) -> TextRun {
        TextRun {
            len,
            // A share of the family's name.
            font: gpui::font(self.family.clone()),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }
}

struct Widths<'a> {
    view: &'a DiagramView,
    window: &'a Window,
    size: Pixels,
}

impl Measure for Widths<'_> {
    fn width(&mut self, text: &str) -> f32 {
        let run = self.view.run(text.len(), Hsla::default());
        // Owned for the text system, which keeps its lines by their text.
        let text = SharedString::from(text.to_string());
        f32::from(
            self.window
                .text_system()
                .shape_line(text, self.size, &[run], None)
                .width,
        )
    }
}

impl IntoElement for DiagramView {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for DiagramView {
    type RequestLayoutState = Drawn;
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
    ) -> (LayoutId, Drawn) {
        let font = window.text_style().font_size.to_pixels(window.rem_size());
        let mut widths = Widths {
            view: self,
            window,
            size: font,
        };
        let drawn = lay(&self.chart, f32::from(font), &mut widths);
        let mut style = Style::default();
        style.size.width = px(drawn.width.ceil()).into();
        style.size.height = px(drawn.height.ceil()).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), drawn)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _drawn: &mut Drawn,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        drawn: &mut Drawn,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let font = window.text_style().font_size.to_pixels(window.rem_size());
        // Lines, heads and corners grow with the text, as the layout does.
        let k = f32::from(font) / 14.0;
        let o = bounds.origin;
        let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
        for edge in &drawn.edges {
            self.paint_edge(edge, k, &at, window);
        }
        for node in &drawn.nodes {
            self.paint_node(node, k, &at, window);
            let total = drawn.line_height * node.lines.len() as f32;
            for (i, line) in node.lines.iter().enumerate() {
                let top = node.y - total / 2.0 + i as f32 * drawn.line_height;
                self.paint_text(line, node.x, top, drawn.line_height, font, &at, window, cx);
            }
        }
        for edge in &drawn.edges {
            if let Some((text, x, y, w, h)) = &edge.label {
                let bg = Bounds::new(at(x - w / 2.0, y - h / 2.0), size(px(*w), px(*h)));
                window.paint_quad(quad(
                    bg,
                    px(4. * k),
                    self.colors.panel,
                    px(0.),
                    self.colors.panel,
                    BorderStyle::Solid,
                ));
                let top = y - drawn.line_height / 2.0;
                self.paint_text(text, *x, top, drawn.line_height, font, &at, window, cx);
            }
        }
    }
}

impl DiagramView {
    /// A line of text centred on `x`, its line's top at `top`.
    #[allow(clippy::too_many_arguments)]
    fn paint_text(
        &self,
        text: &str,
        x: f32,
        top: f32,
        line_height: f32,
        font: Pixels,
        at: &dyn Fn(f32, f32) -> Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let run = self.run(text.len(), self.colors.text);
        // Owned for the text system, as when measured.
        let line = window.text_system().shape_line(
            SharedString::from(text.to_string()),
            font,
            &[run],
            None,
        );
        let left = x - f32::from(line.width) / 2.0;
        let _ = line.paint(at(left, top), px(line_height), window, cx);
    }

    fn paint_node(
        &self,
        node: &Placed,
        k: f32,
        at: &dyn Fn(f32, f32) -> Point<Pixels>,
        window: &mut Window,
    ) {
        let (x, y, w, h) = (node.x, node.y, node.w, node.h);
        let (l, t, r, b) = (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        let boxed = |radius: f32| {
            quad(
                Bounds::new(at(l, t), size(px(w), px(h))),
                px(radius),
                self.colors.node,
                px(k.max(1.0)),
                self.colors.outline,
                BorderStyle::Solid,
            )
        };
        // The corners of a shape drawn as a polygon, built at paint: four to six points.
        let polygon: Option<Vec<(f32, f32)>> = match node.shape {
            NodeShape::Rect => return window.paint_quad(boxed(4.0 * k)),
            NodeShape::Round => return window.paint_quad(boxed(h.min(w) * 0.3)),
            NodeShape::Stadium => return window.paint_quad(boxed(h / 2.0)),
            NodeShape::Circle => return window.paint_quad(boxed(w / 2.0)),
            NodeShape::Subroutine => {
                window.paint_quad(boxed(2.0 * k));
                for side in [l + 6.0 * k, r - 7.0 * k] {
                    let bar = Bounds::new(at(side, t), size(px(k.max(1.0)), px(h)));
                    window.paint_quad(fill(bar, self.colors.outline));
                }
                return;
            }
            NodeShape::Cylinder => {
                window.paint_quad(boxed(6.0 * k));
                let rim = Bounds::new(at(l, t + 8.0 * k), size(px(w), px(k.max(1.0))));
                window.paint_quad(fill(rim, self.colors.outline));
                return;
            }
            NodeShape::Diamond => Some(vec![(x, t), (r, y), (x, b), (l, y)]),
            NodeShape::Hexagon => {
                let c = h / 4.0;
                Some(vec![
                    (l + c, t),
                    (r - c, t),
                    (r, y),
                    (r - c, b),
                    (l + c, b),
                    (l, y),
                ])
            }
            NodeShape::Parallelogram => {
                let c = h * 0.3;
                Some(vec![(l + c, t), (r, t), (r - c, b), (l, b)])
            }
            NodeShape::Trapezoid => {
                let c = h * 0.3;
                Some(vec![(l + c, t), (r - c, t), (r, b), (l, b)])
            }
            NodeShape::Asymmetric => Some(vec![(l, t), (r, t), (r, b), (l, b), (l + h * 0.3, y)]),
        };
        if let Some(points) = polygon {
            // The corners, in the window's pixels, for the fill and for the outline.
            let corners: Vec<Point<Pixels>> =
                points.iter().map(|(px_, py_)| at(*px_, *py_)).collect();
            let mut inside = PathBuilder::fill();
            inside.add_polygon(&corners, true);
            if let Ok(path) = inside.build() {
                window.paint_path(path, self.colors.node);
            }
            let mut edge = PathBuilder::stroke(px(k.max(1.0)));
            edge.add_polygon(&corners, true);
            if let Ok(path) = edge.build() {
                window.paint_path(path, self.colors.outline);
            }
        }
    }

    fn paint_edge(
        &self,
        edge: &Path,
        k: f32,
        at: &dyn Fn(f32, f32) -> Point<Pixels>,
        window: &mut Window,
    ) {
        if edge.line == Line::Unseen || edge.points.len() < 2 {
            return;
        }
        let width = if edge.line == Line::Thick { 2.5 } else { 1.25 } * k;
        let head = 7.0 * k;
        // The line stops where the arrow's head starts: a copy cut short, the tips kept for
        // the heads (a few points).
        let mut points = edge.points.clone();
        let cut = |points: &mut [(f32, f32)], last: usize, before: usize| {
            let (ex, ey) = points[last];
            let (bx, by) = points[before];
            let len = ((ex - bx).powi(2) + (ey - by).powi(2)).sqrt().max(0.001);
            let shorter = (len - head * 0.8).max(0.0) / len;
            points[last] = (bx + (ex - bx) * shorter, by + (ey - by) * shorter);
        };
        let n = points.len();
        if edge.head == Head::Arrow {
            cut(&mut points, n - 1, n - 2);
        }
        if edge.both {
            cut(&mut points, 0, 1);
        }
        let mut b = PathBuilder::stroke(px(width));
        if edge.line == Line::Dotted {
            b = b.dash_array(&[px(3. * k), px(3. * k)]);
        }
        b.move_to(at(points[0].0, points[0].1));
        // Bends rounded: each corner drawn as a curve between the middles of its two sides.
        for i in 1..n - 1 {
            let (px_, py_) = points[i];
            let (nx, ny) = points[i + 1];
            let mid = ((px_ + nx) / 2.0, (py_ + ny) / 2.0);
            let end = if i + 1 == n - 1 { (nx, ny) } else { mid };
            b.curve_to(at(end.0, end.1), at(px_, py_));
        }
        if n == 2 {
            b.line_to(at(points[1].0, points[1].1));
        }
        if let Ok(path) = b.build() {
            window.paint_path(path, self.colors.line);
        }
        let ends = [
            (edge.head, n - 1, n - 2),
            (if edge.both { Head::Arrow } else { Head::None }, 0, 1),
        ];
        for (kind, tip, from) in ends {
            let (tx, ty) = edge.points[tip];
            let (fx, fy) = edge.points[from];
            let len = ((tx - fx).powi(2) + (ty - fy).powi(2)).sqrt().max(0.001);
            let (ux, uy) = ((tx - fx) / len, (ty - fy) / len);
            match kind {
                Head::Arrow => {
                    let (bx, by) = (tx - ux * head, ty - uy * head);
                    let (nx, ny) = (-uy * head * 0.45, ux * head * 0.45);
                    let mut tri = PathBuilder::fill();
                    tri.add_polygon(
                        &[at(tx, ty), at(bx + nx, by + ny), at(bx - nx, by - ny)],
                        true,
                    );
                    if let Ok(path) = tri.build() {
                        window.paint_path(path, self.colors.line);
                    }
                }
                Head::Circle => {
                    let r = 3.5 * k;
                    let dot = Bounds::new(
                        at(tx - ux * r - r, ty - uy * r - r),
                        size(px(2. * r), px(2. * r)),
                    );
                    window.paint_quad(quad(
                        dot,
                        px(r),
                        self.colors.panel,
                        px(1.25 * k),
                        self.colors.line,
                        BorderStyle::Solid,
                    ));
                }
                Head::Cross => {
                    let r = 3.5 * k;
                    let (cx_, cy_) = (tx - ux * r, ty - uy * r);
                    let mut x = PathBuilder::stroke(px(1.25 * k));
                    x.move_to(at(cx_ - r, cy_ - r));
                    x.line_to(at(cx_ + r, cy_ + r));
                    x.move_to(at(cx_ + r, cy_ - r));
                    x.line_to(at(cx_ - r, cy_ + r));
                    if let Ok(path) = x.build() {
                        window.paint_path(path, self.colors.line);
                    }
                }
                Head::None => {}
            }
        }
    }
}
