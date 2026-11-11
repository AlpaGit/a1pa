//! The Analytics' two drawings, painted on canvases (a year of cells as one element, not 371):
//! the grid of the year, one cell per day (seven rows, a column per week), per week or per month,
//! a single neutral hue darker with use (`Theme::heat`); and the chart of a period, a bar per day
//! stacked from its baseline: output, input, read from the cache. The same geometry answers which
//! cell or bar lies under the pointer.

use std::cell::Cell as Slot;
use std::rc::Rc;

use alpaa_engine::tally::{DayTotal, Grouping};
use alpaa_ui::{radius, size};
use gpui::{
    BorderStyle, Bounds, Corners, Edges, Hsla, IntoElement, Pixels, Point, Styled, canvas, point,
    px, quad,
};

/// Where the grid's cells go: `cols` columns (a week each), each cell `unit` wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GridGeom {
    pub cols: usize,
    pub unit: f32,
    pub gap: f32,
}

impl GridGeom {
    /// The geometry for `cols` week columns in `width`: cells as large as fit, at most
    /// `size::GRID_CELL`.
    pub fn fit(cols: usize, width: Pixels) -> GridGeom {
        let gap = f32::from(size::MARK_GAP);
        let cols = cols.max(1);
        let room = (f32::from(width) - gap * (cols - 1) as f32) / cols as f32;
        GridGeom {
            cols,
            unit: room.clamp(2.0, f32::from(size::GRID_CELL)).floor(),
            gap,
        }
    }

    pub fn width(&self) -> Pixels {
        px(self.unit * self.cols as f32 + self.gap * (self.cols.saturating_sub(1)) as f32)
    }

    pub fn height(&self) -> Pixels {
        px(self.unit * 7.0 + self.gap * 6.0)
    }

    /// Where column `col` starts, from the grid's left.
    pub fn x_of(&self, col: usize) -> f32 {
        col as f32 * (self.unit + self.gap)
    }

    /// Cell `k`'s place in the grid, from its top left: a day's in its week's column and its
    /// weekday's row; a week's, its whole column; a month's, a twelfth of the width.
    pub fn rect(&self, k: usize, grouping: Grouping) -> (f32, f32, f32, f32) {
        let full = self.unit * 7.0 + self.gap * 6.0;
        match grouping {
            Grouping::Days => (
                self.x_of(k / 7),
                (k % 7) as f32 * (self.unit + self.gap),
                self.unit,
                self.unit,
            ),
            Grouping::Weeks => (self.x_of(k), 0.0, self.unit, full),
            Grouping::Months => {
                let w = f32::from(self.width());
                let block = (w - self.gap * 11.0) / 12.0;
                (k as f32 * (block + self.gap), 0.0, block, full)
            }
        }
    }

    /// The cell under `at` (from the grid's top left), among `n`.
    pub fn at(&self, at: (f32, f32), n: usize, grouping: Grouping) -> Option<usize> {
        (0..n).find(|&k| {
            let (x, y, w, h) = self.rect(k, grouping);
            at.0 >= x && at.0 < x + w + self.gap && at.1 >= y && at.1 < y + h + self.gap
        })
    }
}

/// What the grid paints: each cell's color, and the rings over the cells chosen, under the keys'
/// cursor and under the pointer.
pub(super) struct GridPaint {
    pub geom: GridGeom,
    pub grouping: Grouping,
    pub colors: Vec<Hsla>,
    pub chosen: Option<usize>,
    pub cursor: Option<usize>,
    pub hovered: Option<usize>,
    pub ring: Hsla,
    pub cursor_ring: Hsla,
    pub hover_ring: Hsla,
}

/// A ring around a mark: a border only, the mark's own corners.
fn ring(b: Bounds<Pixels>, color: Hsla) -> gpui::PaintQuad {
    let grow = size::RING;
    let b = Bounds::new(
        point(b.origin.x - grow, b.origin.y - grow),
        gpui::size(b.size.width + grow * 2., b.size.height + grow * 2.),
    );
    quad(
        b,
        Corners::all(radius::MARK + grow),
        gpui::transparent_black(),
        Edges::all(size::RING),
        color,
        BorderStyle::Solid,
    )
}

/// The grid, painted; `bounds` is written where it lands (the pointer's cell is read from it).
pub(super) fn grid(p: GridPaint, bounds: Rc<Slot<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    let (w, h) = (p.geom.width(), p.geom.height());
    canvas(
        move |b, _, _| bounds.set(Some(b)),
        move |b: Bounds<Pixels>, _, window, _| {
            let at = |k: usize| {
                let (x, y, w, h) = p.geom.rect(k, p.grouping);
                Bounds::new(
                    point(b.origin.x + px(x), b.origin.y + px(y)),
                    gpui::size(px(w), px(h)),
                )
            };
            for (k, color) in p.colors.iter().enumerate() {
                window.paint_quad(quad(
                    at(k),
                    Corners::all(radius::MARK),
                    *color,
                    Edges::default(),
                    gpui::transparent_black(),
                    BorderStyle::Solid,
                ));
            }
            // The rings over the cells, the chosen one strongest.
            for (k, color) in [
                (p.hovered, p.hover_ring),
                (p.cursor, p.cursor_ring),
                (p.chosen, p.ring),
            ] {
                if let Some(k) = k.filter(|k| *k < p.colors.len()) {
                    window.paint_quad(ring(at(k), color));
                }
            }
        },
    )
    .w(w)
    .h(h)
}

/// What the chart paints: the period's days, the colors of their parts (output, input, read from
/// the cache, from the baseline up), its top, the bar under the pointer and the day chosen.
pub(super) struct ChartPaint {
    pub days: Vec<DayTotal>,
    pub parts: [Hsla; 3],
    pub top: u64,
    pub baseline: Hsla,
    pub hovered: Option<usize>,
    pub hover: Hsla,
    pub chosen: Option<usize>,
    pub mark: Hsla,
}

/// Where bar `k` of `n` stands in `width`: its left and its width (at most `size::BAR_MAX`, the
/// rest of its slot left as air).
pub(super) fn bar_x(k: usize, n: usize, width: f32) -> (f32, f32) {
    let gap = f32::from(size::MARK_GAP);
    let n = n.max(1);
    let slot = width / n as f32;
    let w = (slot - gap).clamp(1.0, f32::from(size::BAR_MAX));
    (k as f32 * slot + (slot - w) / 2.0, w)
}

/// The bar under `x` (from the chart's left), among `n`.
pub(super) fn bar_at(x: f32, n: usize, width: f32) -> Option<usize> {
    if n == 0 || x < 0.0 || x >= width {
        return None;
    }
    Some(((x / (width / n as f32)) as usize).min(n - 1))
}

/// The chart, painted; `bounds` is written where it lands.
pub(super) fn chart(p: ChartPaint, bounds: Rc<Slot<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    canvas(
        move |b, _, _| bounds.set(Some(b)),
        move |b: Bounds<Pixels>, _, window, _| {
            let width = f32::from(b.size.width);
            let height = f32::from(b.size.height);
            let gap = f32::from(size::MARK_GAP);
            let n = p.days.len();
            // The bar under the pointer: a quiet column behind it.
            if let Some(k) = p.hovered.filter(|k| *k < n) {
                let slot = width / n as f32;
                window.paint_quad(gpui::fill(
                    Bounds::new(
                        point(b.origin.x + px(k as f32 * slot), b.origin.y),
                        gpui::size(px(slot), b.size.height),
                    ),
                    p.hover,
                ));
            }
            let top = p.top.max(1) as f32;
            for (k, d) in p.days.iter().enumerate() {
                let (x, w) = bar_x(k, n, width);
                let t = d.share.tokens;
                // From the baseline up: output, then input read fresh, then read from the cache.
                let parts = [t.output, t.fresh_input(), t.cache_read];
                let mut y = height;
                let last = parts.iter().rposition(|v| *v > 0);
                // The gaps between the parts come out of the bar's height: a bar at the top of
                // the scale stays within the chart.
                let shown = parts.iter().filter(|v| **v > 0).count();
                let room = (height - gap * shown.saturating_sub(1) as f32).max(1.0);
                for (i, v) in parts.into_iter().enumerate() {
                    if v == 0 {
                        continue;
                    }
                    let h = (v as f32 / top * room).max(1.0);
                    let free_end = Some(i) == last;
                    let corners = if free_end {
                        Corners {
                            top_left: radius::BAR,
                            top_right: radius::BAR,
                            bottom_right: px(0.),
                            bottom_left: px(0.),
                        }
                    } else {
                        Corners::default()
                    };
                    let seg = Bounds::new(
                        point(b.origin.x + px(x), b.origin.y + px(y - h)),
                        gpui::size(px(w), px(h)),
                    );
                    window.paint_quad(quad(
                        seg,
                        corners,
                        p.parts[i],
                        Edges::default(),
                        gpui::transparent_black(),
                        BorderStyle::Solid,
                    ));
                    // The background between two parts: a gap, never a stroke.
                    y -= h + gap;
                }
            }
            // The baseline, a hairline; the day chosen marked under it.
            window.paint_quad(gpui::fill(
                Bounds::new(
                    point(b.origin.x, b.origin.y + b.size.height - size::HAIRLINE),
                    gpui::size(b.size.width, size::HAIRLINE),
                ),
                p.baseline,
            ));
            if let Some(k) = p.chosen.filter(|k| *k < n) {
                let (x, w) = bar_x(k, n, width);
                window.paint_quad(gpui::fill(
                    Bounds::new(
                        point(b.origin.x + px(x), b.origin.y + b.size.height + px(gap)),
                        gpui::size(px(w), size::RING),
                    ),
                    p.mark,
                ));
            }
        },
    )
    .w_full()
    .h(size::CHART)
}

/// `pos` from the top left of `bounds`, if it was drawn.
pub(super) fn within(
    bounds: &Slot<Option<Bounds<Pixels>>>,
    pos: Point<Pixels>,
) -> Option<(f32, f32)> {
    let b = bounds.get()?;
    Some((f32::from(pos.x - b.origin.x), f32::from(pos.y - b.origin.y)))
}

/// A round axis top over `most`: 1, 2 or 5 times a power of ten.
pub(super) fn round_top(most: u64) -> u64 {
    let most = most.max(1);
    let mut p = 1u64;
    while p.saturating_mul(10) <= most {
        p *= 10;
    }
    [1, 2, 5, 10]
        .into_iter()
        .map(|m| m * p)
        .find(|t| *t >= most)
        .unwrap_or(10 * p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A week's cells stack under its column, a month takes a twelfth; the pointer finds the cell
    /// it is over, gaps belonging to the cell before.
    #[test]
    fn the_grid_finds_the_cell_under_the_pointer() {
        let g = GridGeom::fit(53, px(640.));
        assert_eq!(g.unit, 10.0);
        assert_eq!(g.at((0.0, 0.0), 371, Grouping::Days), Some(0));
        assert_eq!(
            g.at((13.0, 25.0), 371, Grouping::Days),
            Some(9),
            "column 1, row 2"
        );
        assert_eq!(g.at((13.0, 80.0), 53, Grouping::Weeks), Some(1));
        assert_eq!(
            g.at((f32::from(g.width()) - 1.0, 5.0), 12, Grouping::Months),
            Some(11)
        );
        assert_eq!(g.at((-1.0, 5.0), 12, Grouping::Months), None);
        let narrow = GridGeom::fit(53, px(512.));
        assert!(f32::from(narrow.width()) <= 512.0);
    }

    /// Bars keep to their slot and to the widest a bar may be; the axis rounds up to a round top.
    #[test]
    fn bars_and_the_axis() {
        let (x, w) = bar_x(0, 30, 600.0);
        assert_eq!(w, 18.0);
        assert_eq!(x, 1.0);
        assert_eq!(bar_x(0, 3, 600.0).1, 24.0, "never wider than a bar may be");
        assert_eq!(bar_at(599.0, 30, 600.0), Some(29));
        assert_eq!(bar_at(600.0, 30, 600.0), None);
        assert_eq!(round_top(1_234_567), 2_000_000);
        assert_eq!(round_top(5_000), 5_000);
        assert_eq!(round_top(0), 1);
    }
}
