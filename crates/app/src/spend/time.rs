//! Where the agents' time went in the Analytics' period (`alpaa_engine::timing`): a thin bar split
//! into the five parts, the build's the strongest and the thinking's the quietest (`Theme::parts`),
//! over a row for each part that took any (its name, its time, its share). A period of chats
//! alone is all thinking and answering: the bar says so, and nothing more.

use alpaa_engine::tally::said as tsaid;
use alpaa_engine::timing::{Part, Times, said};
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, size, space};
use gpui::{AnyElement, Context, Hsla, IntoElement, ParentElement, Pixels, Styled, div};

use super::Spend;
use super::lists::{figure_row, section};

impl Spend {
    /// The period's agents' time: its bar, its total, a row per part that took any.
    pub(super) fn render_time(&self, cx: &mut Context<Self>) -> AnyElement {
        // The few colors drawn, copied out of the theme (each a few floats).
        let (parts, text, muted, faint) = {
            let t = cx.theme();
            (t.parts, t.text, t.text_muted, t.text_faint)
        };
        let Some(data) = &self.analytics.data else {
            return div().into_any_element();
        };
        let t = data.time;
        let out = section(said::title(), cx);
        if t.is_empty() {
            return out
                .child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(faint)
                        .child(said::nothing()),
                )
                .into_any_element();
        }
        let all = t.total().max(1) as f32;
        let rows = Part::ALL.into_iter().filter(|p| t.of(*p) > 0).map(|p| {
            let pct = t.of(p) as f32 / all * 100.0;
            figure_row(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(size::GRID_CELL)
                            .rounded(alpaa_ui::radius::MARK)
                            .bg(parts[p.index()]),
                    )
                    .child(div().text_color(text).child(said::part(p))),
                said::duration(t.of(p)),
                // Built for the frame: a few bytes per row.
                Some(tsaid::percent().replace("{n}", &format!("{pct:.0}"))),
                0,
                false,
                cx,
            )
        });
        // Built for the frame: five rows at most.
        let rows: Vec<AnyElement> = rows.collect();
        out.child(segmented(&t, parts, size::DOT, Some(1.0)))
            .child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(muted)
                    .child(said::total().replace("{time}", &said::duration(t.total()))),
            )
            .children(rows)
            .into_any_element()
    }
}

/// A thin bar split into the parts of `t`, each as wide as its share (a part at zero draws
/// nothing), the background between two parts; `of`: the share of the row it fills (None: none
/// at all, an empty row keeping its height).
pub(super) fn segmented(
    t: &Times,
    colors: [Hsla; 5],
    height: Pixels,
    of: Option<f32>,
) -> gpui::Div {
    let all = t.total().max(1) as f32;
    let bar = div()
        .h_full()
        .w(gpui::relative(of.unwrap_or(0.0).clamp(0.0, 1.0)))
        .flex()
        .gap(size::MARK_GAP)
        .children(Part::ALL.into_iter().filter(|p| t.of(*p) > 0).map(|p| {
            div()
                .h_full()
                .flex_basis(gpui::relative(t.of(p) as f32 / all))
                .flex_grow()
                .min_w(size::MARK_GAP)
                .rounded(alpaa_ui::radius::MARK)
                .bg(colors[p.index()])
        }));
    div().w_full().h(height).flex().child(bar)
}

/// A time's parts that took any, each as its mark (the color the bars and the legend give it)
/// and its time: short enough for a line.
pub(super) fn part_marks(t: &Times, colors: [Hsla; 5]) -> Vec<gpui::Div> {
    // Built for the line of a frame: five items at most.
    Part::ALL
        .into_iter()
        .filter(|p| t.of(*p) > 0)
        .map(|p| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(space::S1)
                .child(
                    div()
                        .size(size::GRID_CELL)
                        .rounded(alpaa_ui::radius::MARK)
                        .bg(colors[p.index()]),
                )
                .child(said::duration(t.of(p)))
        })
        .collect()
}
