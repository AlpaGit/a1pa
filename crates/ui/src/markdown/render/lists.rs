//! Lists and tables: a marker before each item, a row of cells, scrolled across when wide. Their
//! pieces of text are copied as they read: an item per line with its marker, a cell per tab.

use gpui::{
    AnyElement, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::super::model::{Align, Inline, ListItem, Table};
use super::super::select::Joint;
use super::{Renderer, TextCtx};
use crate::icon::{Icon, IconName, IconSize};
use crate::theme::{StyledExt, TextSize, size, space};

impl Renderer {
    pub(super) fn list(
        &mut self,
        start: Option<u64>,
        items: &[ListItem],
        ctx: TextCtx,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let tight = items.iter().all(|item| item.blocks.len() <= 1);
        // The markers' column, as wide as the widest marker of the list needs (a list that a
        // message starts at 2025 has five-character markers), the same for every item.
        let widest = start.map_or(1, |first| {
            let last = first + items.len().saturating_sub(1) as u64;
            last.checked_ilog10()
                .map_or(1, |digits| digits as usize + 1)
                + 1
        });
        let gutter = match widest {
            0..=2 => space::S6,
            3 => space::S8,
            4 | 5 => space::S12,
            _ => space::S16,
        };
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(ix, item)| {
                // Copied before the item's text: what reads as its marker in plain text (a short
                // string per item, made once per render).
                let lead: SharedString = match (item.task, start) {
                    (Some(true), _) => "- [x] ".into(),
                    (Some(false), _) => "- [ ] ".into(),
                    (None, Some(first)) => format!("{}. ", first + ix as u64).into(),
                    (None, None) => "- ".into(),
                };
                let marker: AnyElement = match (item.task, start) {
                    (Some(done), _) => div()
                        .h(ctx.size.line_height())
                        .flex()
                        .items_center()
                        .child(
                            Icon::new(if done {
                                IconName::SquareCheck
                            } else {
                                IconName::Square
                            })
                            .size(IconSize::Sm)
                            .color(if done {
                                theme.accent
                            } else {
                                theme.text_muted
                            }),
                        )
                        .into_any_element(),
                    (None, Some(first)) => format!("{}.", first + ix as u64).into_any_element(),
                    (None, None) => "-".into_any_element(),
                };
                // The first item follows what came before as a block does; the others go on
                // the next line.
                if ix > 0 {
                    self.joint = Joint::Line;
                }
                self.lead = Some(lead);
                div()
                    .flex()
                    .w_full()
                    .child(
                        div()
                            .flex_none()
                            .w(gutter)
                            .text_scale(ctx.size)
                            .text_color(theme.text_muted)
                            .child(marker),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(space::S2)
                            .children(self.blocks(&item.blocks, ctx)),
                    )
                    .into_any_element()
            })
            .collect();
        // An item with no text leaves its marker to nothing.
        self.lead = None;
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(if tight { space::S1 } else { space::S2 })
            .children(rows)
            .into_any_element()
    }

    pub(super) fn table(&mut self, table: &Table, ctx: TextCtx) -> AnyElement {
        let text = self.theme.text;
        let columns = table
            .head
            .len()
            .max(table.rows.iter().map(Vec::len).max().unwrap_or(0));
        let cell_ctx = TextCtx {
            size: TextSize::Md,
            ..ctx
        };
        let head_ctx = TextCtx {
            weight: gpui::FontWeight::SEMIBOLD,
            ..cell_ctx
        };
        // GPUI owns these elements through layout; build the exact row count once per render.
        let mut rows = Vec::with_capacity(table.rows.len() + 1);
        rows.push(self.table_row(&table.head, &table.aligns, columns, head_ctx, true));
        let count = table.rows.len();
        for (ix, row) in table.rows.iter().enumerate() {
            let last = ix + 1 == count;
            self.joint = Joint::Line;
            rows.push(self.table_row(row, &table.aligns, columns, cell_ctx, !last));
        }
        self.scrollers += 1;
        // Give every row the same finite width before flex distributes its cells. An intrinsic
        // width lets a long cell stretch the whole table and hide subsequent columns.
        // Many columns still scroll across at the shared minimum width.
        let mut scroller = div()
            .id(("md-table", self.scrollers))
            .flex()
            .w_full()
            .overflow_x_scroll();
        scroller.style().restrict_scroll_to_axis = Some(true);
        scroller
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .min_w(size::TABLE_CELL_MIN * columns as f32)
                    .flex_shrink_0()
                    .text_color(text)
                    .children(rows),
            )
            .into_any_element()
    }

    fn table_row(
        &mut self,
        cells: &[Inline],
        aligns: &[Align],
        columns: usize,
        ctx: TextCtx,
        separator: bool,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let empty = Inline::default();
        let cells: Vec<AnyElement> = (0..columns)
            .map(|ix| {
                let content = cells.get(ix).unwrap_or(&empty);
                let align = aligns.get(ix).copied().unwrap_or_default();
                if ix > 0 {
                    self.joint = Joint::Cell;
                }
                div()
                    .flex_1()
                    .min_w(size::TABLE_CELL_MIN)
                    .px(space::S3)
                    .py(space::S2)
                    .text_scale(ctx.size)
                    .font_weight(ctx.weight)
                    .cursor_text()
                    // Aligned by the cell, not the text: GPUI 0.2.2 maps the pointer to a character
                    // as if every line started at the left.
                    .map(|cell| match align {
                        Align::Left => cell,
                        Align::Center => cell.flex().justify_center(),
                        Align::Right => cell.flex().justify_end(),
                    })
                    .child(self.inline(content, ctx))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .w_full()
            .when(separator, |row| {
                row.border_b(size::HAIRLINE).border_color(theme.border)
            })
            .children(cells)
            .into_any_element()
    }
}
