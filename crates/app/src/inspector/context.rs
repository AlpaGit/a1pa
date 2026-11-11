//! Where the context goes, over the inspector's lines (item 41): the kinds of call told (a
//! turn, a compaction, a title...), one chosen; its parts in one bar against the model's
//! window, then a row a part with its bytes, its tokens in the last call and the average of
//! this run's calls; under the skills, each skill; under the memory, its levels; under the
//! instruction files a coding agent's CLI loads, each file and its share, with the action that
//! optimizes them beside. What the provider counted is said under the rows, or that the weights
//! are estimates, and the rate the bytes were made tokens at.

use alpaa_engine::context::said::{self, ORDER, step};
use alpaa_engine::context::{Call, Part};
use alpaa_engine::tally::said::{bytes, tokens};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AnyElement, Context, Hsla, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder,
};

use super::Inspector;

impl Inspector {
    /// Shows the spread of `call`.
    fn choose_call(&mut self, call: Call, cx: &mut Context<Self>) {
        self.call = call;
        self.list.splice(0..1, 1);
        cx.notify();
    }

    /// The section's pieces, each to sit right in the page's column: a text that wraps (the line
    /// under the rows) or a row that wraps (the kinds) under a column of its own, without a width,
    /// was measured on another number of lines than it was drawn on (GPUI 0.2.2 answers a size
    /// asked without a width with the last layout's), the lines below it pushed down or drawn
    /// over it. Says that nothing came yet for a conversation no call has gone in this run.
    pub(super) fn render_context(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // Copied out of the model's thread: the frame draws from it (a few dozen numbers), with
        // the kinds told for the choice.
        let (spread, kinds) = {
            let m = self.model.read(cx);
            let last = m
                .current
                .as_ref()
                .and_then(|id| m.threads.get(id))
                .map(|t| &t.spreads);
            (
                last.and_then(|l| l.shown(self.call)).cloned(),
                last.map(|l| l.kinds()).unwrap_or_default(),
            )
        };
        // The colors drawn, copied out of the theme (each a few floats).
        let (ramp, text, muted, faint, track) = {
            let t = cx.theme();
            (t.parts, t.text, t.text_muted, t.text_faint, t.bg_surface)
        };
        let title = div()
            .pt(space::S4)
            .text_scale(TextSize::Md)
            .text_color(text)
            .child(said::title())
            .into_any_element();
        let Some(s) = spread else {
            // Allocated for the frame: two pieces.
            return vec![
                title,
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(faint)
                    .child(said::nothing())
                    .into_any_element(),
            ];
        };
        // The kinds told, side by side, the one shown pressed (Tab reaches each); each button
        // keeps its id by its kind, whatever kinds come before it.
        let choice = (kinds.len() > 1).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(space::S2)
                .children(kinds.into_iter().map(|c| {
                    Button::new(("context-call", c as usize), said::call(c))
                        .variant(if c == s.call {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_call(c, cx)))
                }))
        });
        let used = said::used(&s);
        let weighed: u64 = ORDER.iter().map(|p| s.tokens_of(*p)).sum();
        // The parts against the window: the track is the window (or what was counted, or
        // weighed, when more), the parts fill their share of it, each as wide as its own share, a
        // small gap between two, a part however small still seen.
        let whole = s.window.max(used).max(weighed).max(1);
        let parts = div()
            .h_full()
            .w(gpui::relative(weighed as f32 / whole as f32))
            .flex()
            .gap(size::MARK_GAP)
            .children(ORDER.into_iter().filter(|p| s.tokens_of(*p) > 0).map(|p| {
                div()
                    .h_full()
                    .flex_basis(gpui::relative(
                        s.tokens_of(p) as f32 / weighed.max(1) as f32,
                    ))
                    .flex_grow()
                    .min_w(size::MARK_GAP)
                    .rounded(radius::MARK)
                    .bg(ramp[step(p)])
            }));
        // Stretched by the page's column.
        let bar = div()
            .h(size::DOT)
            .flex()
            .rounded(radius::MARK)
            .bg(track)
            .child(parts);
        // No average yet (a first call not counted): its column says nothing.
        let averaged = !s.average.is_empty();
        let average = |p: Part| {
            s.average
                .iter()
                .find(|a| a.part == p)
                .map_or(0, |a| a.tokens)
        };
        let head = row(
            div().text_color(faint).child(""),
            [said::bytes_head(), said::last(s.call), said::on_average()],
            faint,
        );
        // Built for the frame: a row a part and its details, a few dozen at most.
        let mut rows: Vec<AnyElement> = vec![head.into_any_element()];
        for p in ORDER {
            let (last, avg) = (s.tokens_of(p), average(p));
            if last == 0 && avg == 0 {
                continue;
            }
            let name = div()
                .flex()
                .items_center()
                .gap(space::S2)
                .min_w_0()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(size::GRID_CELL)
                        .rounded(radius::MARK)
                        .bg(ramp[step(p)]),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_color(text)
                        .child(OneLine::new(said::part(p))),
                )
                .when(p == Part::Instructions, |d| {
                    d.child(
                        Button::new("context-optimize", said::optimize())
                            .link()
                            .small()
                            .on_click(|_, window, cx| {
                                window.dispatch_action(
                                    Box::new(crate::actions::OptimizeInstructions),
                                    cx,
                                );
                            }),
                    )
                });
            let b = s.bytes_of(p);
            // Allocated: the figures, drawn where they are made.
            let weight = if b > 0 { bytes(b) } else { String::new() };
            let last = tokens(last);
            // Allocated: the figure, drawn where it is made (none without an average yet).
            let avg = if averaged { tokens(avg) } else { String::new() };
            rows.push(row(name, [&weight, &last, &avg], muted).into_any_element());
            let detail = |label: String, b: u64, t: u64| {
                let label = div().pl(space::S6).min_w_0().text_color(faint).child(label);
                row(label, [&bytes(b), &tokens(t), ""], faint).into_any_element()
            };
            if p == Part::Skills {
                for k in &s.skills {
                    rows.push(detail(said::skill(k), k.bytes, k.tokens));
                }
            }
            if p == Part::Memory {
                for l in &s.levels {
                    rows.push(detail(said::level_name(l.level), l.bytes, l.tokens));
                }
            }
            if p == Part::Instructions {
                for f in &s.instructions {
                    // Owned: the file's place and share, drawn where they are made.
                    let shown = said::file(&f.path.display().to_string(), f.tokens, &s);
                    let label = div()
                        .pl(space::S6)
                        .min_w_0()
                        .text_color(faint)
                        .child(OneLine::new(shown).keep_end());
                    let (b, t) = (bytes(f.bytes), tokens(f.tokens));
                    rows.push(row(label, [&b, &t, ""], faint).into_any_element());
                }
            }
        }
        if s.window > used {
            let free = div().text_color(faint).child(said::free());
            let left = tokens(s.window - used);
            rows.push(row(free, ["", &left, ""], faint).into_any_element());
        }
        let said_under = said::under(&s);
        // Allocated for the frame: the section's few pieces, in the page's column.
        let mut out = vec![title];
        out.extend(choice.map(IntoElement::into_any_element));
        out.push(bar.into_any_element());
        out.push(
            div()
                .flex()
                .flex_col()
                .text_scale(TextSize::Sm)
                .children(rows)
                .into_any_element(),
        );
        out.push(
            div()
                .text_scale(TextSize::Sm)
                .text_color(faint)
                .child(said_under)
                .into_any_element(),
        );
        out
    }
}

/// A row: its name, then its bytes and two figures in columns of their own, right-aligned.
fn row(name: impl IntoElement, [weight, last, avg]: [&str; 3], color: Hsla) -> gpui::Div {
    // Owned: the figures, drawn where they are made.
    let figure = |t: &str| {
        div()
            .w(size::TABLE_CELL_MIN)
            .flex_shrink_0()
            .flex()
            .justify_end()
            .text_color(color)
            .child(t.to_string())
    };
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(space::S3)
        .py(space::S1)
        .child(div().flex_1().min_w_0().child(name))
        .child(figure(weight))
        .child(figure(last))
        .child(figure(avg))
}
