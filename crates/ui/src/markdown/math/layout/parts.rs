//! The structures of a formula set: fractions, roots, delimiters, big operators, accents,
//! braces and tables.

use super::{AXIS, Item, Laid, OP_MIDDLE, Setter, Shape, frac_inner, script_of};
use crate::markdown::math::{Accent, Class, Delim, Face, Node, Style, TableKind};

impl Setter<'_> {
    pub(super) fn frac(&mut self, num: &[Node], den: &[Node], rule: bool, style: Style) -> Laid {
        let size = self.size(style);
        let inner = frac_inner(style);
        let num = self.list(num, inner);
        let den = self.list(den, inner);
        let t = self.rule(style);
        let gap = if style == Style::Display { 0.16 } else { 0.1 } * size
            + if rule { 0.0 } else { 0.1 * size };
        let pad = 0.1 * size;
        let width = num.width.max(den.width) + 2.0 * pad;
        let axis = AXIS * size;
        let num_y = -(axis + t / 2.0 + gap + num.descent);
        let den_y = -axis + t / 2.0 + gap + den.ascent;
        let mut out = Laid {
            width,
            ascent: -num_y + num.ascent,
            descent: den_y + den.descent,
            items: Vec::new(),
        };
        if rule {
            out.items.push(Item::Rule {
                x: pad / 2.0,
                y: -axis - t / 2.0,
                w: width - pad,
                h: t,
            });
        }
        let (nw, dw) = (num.width, den.width);
        out.place(num, (width - nw) / 2.0, num_y);
        out.place(den, (width - dw) / 2.0, den_y);
        out
    }

    pub(super) fn sqrt(&mut self, index: Option<&[Node]>, body: &[Node], style: Style) -> Laid {
        let size = self.size(style);
        let body = self.list(body, style);
        let t = self.rule(style);
        let gap = 0.14 * size;
        let height = body.ascent.max(0.7 * size) + gap + t + body.descent.max(0.1 * size);
        let sign = 0.5 * size + 0.08 * height;
        let index = index.map(|i| self.list(i, Style::ScriptScript));
        let shift = index
            .as_ref()
            .map_or(0.0, |i| (i.width - 0.45 * sign).max(0.0));
        let top = -(body.ascent.max(0.7 * size) + gap + t);
        let mut out = Laid {
            width: shift + sign + body.width + 0.12 * size,
            ascent: -top + 0.04 * size,
            descent: body.descent.max(0.1 * size),
            items: Vec::new(),
        };
        out.items.push(Item::Shape {
            shape: Shape::Radical,
            x: shift,
            y: top,
            w: sign,
            h: height,
            stroke: t,
        });
        out.items.push(Item::Rule {
            x: shift + sign - t / 2.0,
            y: top,
            w: body.width + 0.12 * size + t / 2.0,
            h: t,
        });
        if let Some(i) = index {
            let y = top + 0.55 * height - i.descent;
            out.ascent = out.ascent.max(-y + i.ascent);
            out.place(i, 0.0, y);
        }
        out.place(body, shift + sign + 0.06 * size, 0.0);
        out
    }

    /// A delimiter drawn `total` tall, its middle on the axis.
    pub(super) fn delimiter(&mut self, delim: Delim, total: f32, style: Style) -> Laid {
        let size = self.size(style);
        let width = match delim {
            Delim::Nothing => 0.0,
            Delim::Bar => 0.28 * size,
            Delim::DoubleBar => 0.42 * size,
            Delim::Brace(_) => 0.42 * size + 0.04 * total,
            Delim::Slash => 0.4 * size + 0.15 * total,
            _ => 0.32 * size + 0.05 * total,
        };
        let axis = AXIS * size;
        let top = -axis - total / 2.0;
        let mut out = Laid {
            width,
            ascent: axis + total / 2.0,
            descent: (total / 2.0 - axis).max(0.0),
            items: Vec::new(),
        };
        if delim != Delim::Nothing {
            out.items.push(Item::Shape {
                shape: Shape::Delim(delim),
                x: 0.0,
                y: top,
                w: width,
                h: total,
                stroke: (self.rule(style) * 1.2).max(1.0),
            });
        }
        out
    }

    pub(super) fn delimited(
        &mut self,
        left: Delim,
        body: Laid,
        right: Delim,
        style: Style,
    ) -> Laid {
        let size = self.size(style);
        let axis = AXIS * size;
        let half = (body.ascent - axis).max(body.descent + axis) + 0.08 * size;
        let total = (2.0 * half).max(1.1 * size);
        let l = self.delimiter(left, total, style);
        let r = self.delimiter(right, total, style);
        let pad = 0.06 * size;
        let mut out = Laid {
            width: l.width + pad + body.width + pad + r.width,
            ascent: body.ascent.max(l.ascent),
            descent: body.descent.max(l.descent),
            items: Vec::new(),
        };
        let (lw, bw) = (l.width, body.width);
        out.place(l, 0.0, 0.0);
        out.place(body, lw + pad, 0.0);
        out.place(r, lw + pad + bw + pad, 0.0);
        out
    }

    pub(super) fn big_op(&mut self, text: &str, style: Style) -> Laid {
        let size = self.size(style);
        let big = if style == Style::Display {
            1.6 * size
        } else {
            1.15 * size
        };
        let width = self.measure.width(text, Face::default(), big);
        // Its middle on the axis: its baseline set below the formula's by the difference.
        let y = OP_MIDDLE * big - AXIS * size;
        let half = 0.62 * big;
        Laid {
            width: width + 0.04 * size,
            ascent: AXIS * size + half,
            descent: (half - AXIS * size).max(0.0),
            // The part's one item, owned by the formula's drawing.
            items: vec![Item::Text {
                x: 0.0,
                y,
                // Owned: the items outlive the tree.
                text: text.to_string(),
                face: Face::default(),
                size: big,
            }],
        }
    }

    pub(super) fn accent(&mut self, accent: Accent, body: &[Node], style: Style) -> Laid {
        let size = self.size(style);
        let body = self.list(body, style);
        let t = self.rule(style);
        let mut out = Laid {
            width: body.width,
            ascent: body.ascent,
            descent: body.descent,
            items: Vec::new(),
        };
        match accent {
            Accent::Mark(mark) => {
                let m = self.text(mark, Face::default(), size);
                let y = -body.ascent + 0.55 * size;
                out.ascent = body.ascent + 0.25 * size;
                let x = (body.width - m.width) / 2.0 + 0.05 * size;
                out.place(m, x, y);
            }
            Accent::Over => {
                let y = -body.ascent - 0.1 * size - t;
                out.items.push(Item::Rule {
                    x: 0.0,
                    y,
                    w: body.width,
                    h: t,
                });
                out.ascent = -y;
            }
            Accent::Under => {
                let y = body.descent + 0.08 * size;
                out.items.push(Item::Rule {
                    x: 0.0,
                    y,
                    w: body.width,
                    h: t,
                });
                out.descent = y + t;
            }
            Accent::Arrow => {
                let h = 0.24 * size;
                let y = -body.ascent - 0.08 * size - h;
                out.items.push(Item::Shape {
                    shape: Shape::Arrow,
                    x: 0.0,
                    y,
                    w: body.width.max(0.5 * size),
                    h,
                    stroke: t,
                });
                out.ascent = -y;
                out.width = out.width.max(0.5 * size);
            }
        }
        out.place(body, 0.0, 0.0);
        out
    }

    pub(super) fn brace(
        &mut self,
        over: bool,
        body: &[Node],
        note: Option<&[Node]>,
        style: Style,
    ) -> Laid {
        let size = self.size(style);
        let body = self.list(body, style);
        let t = self.rule(style);
        let h = 0.3 * size;
        let gap = 0.08 * size;
        let y = if over {
            -body.ascent - gap - h
        } else {
            body.descent + gap
        };
        let shape = Laid {
            width: body.width,
            ascent: if over { -y } else { 0.0 },
            descent: if over { 0.0 } else { y + h },
            // The part's one item, owned by the formula's drawing.
            items: vec![Item::Shape {
                shape: Shape::Brace(over),
                x: 0.0,
                y,
                w: body.width,
                h,
                stroke: t,
            }],
        };
        let note = note.map(|n| self.list(n, script_of(style)));
        // The brace and the body as one base, the note beyond the brace.
        let mut base = Laid {
            width: body.width,
            ascent: body.ascent.max(shape.ascent),
            descent: body.descent.max(shape.descent),
            items: Vec::new(),
        };
        base.place(shape, 0.0, 0.0);
        base.place(body, 0.0, 0.0);
        if over {
            self.stack_laid(base, note, None, style)
        } else {
            self.stack_laid(base, None, note, style)
        }
    }

    pub(super) fn table(&mut self, rows: &[Vec<Vec<Node>>], kind: TableKind, style: Style) -> Laid {
        let size = self.size(style);
        // Equations aligned or gathered keep the display; the cells of a matrix or of cases are
        // set as in a line.
        let inner = match kind {
            TableKind::Aligned | TableKind::Gathered => style,
            _ => style.max(Style::Text),
        };
        // Every cell set, row by row: a table of a formula, a few cells.
        let mut cells: Vec<Vec<Laid>> = Vec::with_capacity(rows.len());
        for row in rows {
            let mut set = Vec::with_capacity(row.len());
            for (c, cell) in row.iter().enumerate() {
                // An aligned relation keeps its space on the left (`&=`).
                let after =
                    (kind == TableKind::Aligned && !c.is_multiple_of(2)).then_some(Class::Ord);
                let laid = self.list_after(cell, inner, after);
                set.push(laid);
            }
            cells.push(set);
        }
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        // One width per column of the table, read by every row.
        let mut widths = vec![0.0f32; columns];
        for row in &cells {
            for (c, cell) in row.iter().enumerate() {
                widths[c] = widths[c].max(cell.width);
            }
        }
        let gap_after = |c: usize| match kind {
            TableKind::Aligned if c.is_multiple_of(2) => 0.0,
            TableKind::Aligned => 1.2 * size,
            TableKind::Cases => 1.0 * size,
            _ => 0.9 * size,
        };
        let lead = 0.3 * size;
        // Each row's reach above and below: one pair per row, read twice.
        let heights: Vec<(f32, f32)> = cells
            .iter()
            .map(|row| {
                row.iter().fold((0.7 * size, 0.2 * size), |(a, d), c| {
                    (a.max(c.ascent), d.max(c.descent))
                })
            })
            .collect();
        let total: f32 = heights.iter().map(|(a, d)| a + d).sum::<f32>()
            + lead * heights.len().saturating_sub(1) as f32;
        let mut body = Laid::default();
        let mut y = 0.0;
        for (row, (a, d)) in cells.into_iter().zip(&heights) {
            let baseline = y + a;
            let mut x = 0.0;
            for (c, cell) in row.into_iter().enumerate() {
                let room = widths[c];
                let dx = match kind {
                    TableKind::Cases => 0.0,
                    TableKind::Aligned if c.is_multiple_of(2) => room - cell.width,
                    TableKind::Aligned => 0.0,
                    _ => (room - cell.width) / 2.0,
                };
                body.place(cell, x + dx, baseline);
                x += room + gap_after(c);
            }
            y = baseline + d + lead;
        }
        body.width = widths
            .iter()
            .enumerate()
            .map(|(c, w)| w + if c + 1 < columns { gap_after(c) } else { 0.0 })
            .sum();
        // The table's middle on the axis: its items moved up from its top.
        let axis = AXIS * size;
        let top = -axis - total / 2.0;
        let mut table = Laid {
            width: body.width,
            ascent: -top,
            descent: total + top,
            items: Vec::new(),
        };
        table.place(body, 0.0, top);
        match kind {
            TableKind::Matrix(left, right) => self.delimited(left, table, right, style),
            TableKind::Cases => self.delimited(Delim::Brace(true), table, Delim::Nothing, style),
            _ => table,
        }
    }
}
