//! The shape of a setting on the page: a row, its title in plain text and a short hint under it
//! (small, muted), its control on the right; the rows of one subject in a card on the surface,
//! with no border nor line between them (AGENTS.md §4: space and a light background). A setting
//! whose control is a list or a field shows it under its words, the card's width.

use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, radius, size, space};

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, IntoElement, ParentElement, Pixels, SharedString, Styled, canvas,
    div, prelude::FluentBuilder,
};

use super::wrapping;

thread_local! {
    /// The width of the page's column on this frame, set by the page before its rows are made
    /// (on the window's thread, where the page is drawn).
    static COLUMN: Cell<Pixels> = const { Cell::new(Pixels::ZERO) };
}

/// The page's column is `width` wide on this frame.
pub(super) fn set_column(width: Pixels) {
    COLUMN.with(|c| c.set(width));
}

/// The page's column on this frame.
pub(super) fn column() -> Pixels {
    COLUMN.with(Cell::get)
}

/// A text that wraps, `inset` narrower than the column, in a box of that definite width: GPUI
/// 0.2.2 measures a text under a box of no definite width at another width than it draws it
/// (beside a control it ran over the next row; under a few columns, its card kept the height of
/// a narrower measure, a gap under it).
fn sized(text: SharedString, inset: Pixels) -> Div {
    definite(wrapping(text), inset)
}

/// `d` as wide as the column less `inset`, a definite width (a row of swatches that wraps, a
/// field): measured without one, a row that wraps took a line per item, a gap under it.
fn definite(d: Div, inset: Pixels) -> Div {
    let column = COLUMN.with(Cell::get);
    d.when(column > inset, |d| d.w(column - inset))
}

/// A setting's hint, under its title, as wide as the card's rows; a second line of it (a state)
/// goes under the first the same way.
pub(super) fn hint_line(hint: SharedString, cx: &App) -> Div {
    sized(hint, space::S4 * 2.)
        .text_scale(TextSize::Sm)
        .text_color(cx.theme().text_muted)
}

/// A row: the setting's title on the left, on one line (cut at the room there is), its control
/// on the right, then its hint under them.
pub(super) fn row(
    title: &'static str,
    hint: Option<&'static str>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row_owned(
        title.into(),
        hint.map(SharedString::new_static),
        control,
        cx,
    )
}

/// `row`, with words made for the frame (a model's name, an account's).
pub(super) fn row_owned(
    title: SharedString,
    hint: Option<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .px(space::S4)
        .py(space::S3)
        .flex()
        .flex_col()
        .gap(space::S1)
        .child(
            div()
                .w_full()
                .min_h(size::CONTROL_SM)
                .flex()
                .items_center()
                .gap(space::S4)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .text_scale(TextSize::Md)
                        .text_color(theme.text)
                        .child(OneLine::new(title)),
                )
                .child(div().flex_none().flex().justify_end().child(control)),
        )
        .when_some(hint, |d, hint| d.child(hint_line(hint, cx)))
}

/// A setting whose control goes under its words, the card's width (a list, a field, swatches).
pub(super) fn block(
    title: &'static str,
    hint: Option<&'static str>,
    content: impl IntoElement,
    cx: &App,
) -> Div {
    div()
        .w_full()
        .px(space::S4)
        .py(space::S3)
        .flex()
        .flex_col()
        .gap(space::S1)
        .child(
            sized(title.into(), space::S4 * 2.)
                .text_scale(TextSize::Md)
                .text_color(cx.theme().text),
        )
        .when_some(hint, |d, hint| d.child(hint_line(hint.into(), cx)))
        .child(
            definite(div().w_full(), space::S4 * 2.)
                .pt(space::S2)
                .flex()
                .flex_col()
                .child(content),
        )
}

/// What a row holds beyond its line (the list of an image's makers, the switch's details), under
/// the row, the card's width, indented as its words.
pub(super) fn under(content: impl IntoElement) -> Div {
    definite(div().w_full(), Pixels::ZERO)
        .px(space::S4)
        .pb(space::S3)
        .flex()
        .flex_col()
        .gap(space::S3)
        .child(content)
}

/// A field on a card (a name, an instruction): on the page's background, rounded, its text
/// inset as the rows' words are.
pub(super) fn field(content: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .px(space::S3)
        .py(space::S2)
        .rounded(radius::SM)
        .bg(cx.theme().bg_app)
        .child(content)
}

/// A line in a card in place of its rows (none yet, being read): quiet, as wide as the rows'
/// words.
pub(super) fn quiet(text: SharedString, cx: &App) -> Div {
    div().w_full().px(space::S4).py(space::S3).child(
        sized(text, space::S4 * 2.)
            .text_scale(TextSize::Sm)
            .text_color(cx.theme().text_muted),
    )
}

/// `d` measured as it is drawn, its bounds written to `cell` (for the page to bring it into
/// view, `Settings::reveal_open_row`).
pub(super) fn measured<E: ParentElement + Styled>(
    d: E,
    cell: &Rc<Cell<Option<Bounds<Pixels>>>>,
) -> E {
    // A share of the page's cell for the measure's closure (a count).
    let cell = Rc::clone(cell);
    d.relative().child(
        canvas(move |b, _, _| cell.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
    )
}

/// A quiet line under a card, that says what its rows are: fainter than a card's title, which
/// it never reads as.
pub(super) fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    sized(text.into(), Pixels::ZERO)
        .text_scale(TextSize::Sm)
        .text_color(cx.theme().text_faint)
}

/// The rows of one subject, on the surface, rounded; `title`, when given, quiet above it. The
/// rows come as a list made for the frame: a card holds a handful.
pub(super) fn card(title: Option<&'static str>, rows: Vec<AnyElement>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(space::S2)
        .when_some(title, |d, title| {
            d.child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(title),
            )
        })
        .child(
            div()
                .w_full()
                .py(space::S1)
                .flex()
                .flex_col()
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .children(rows),
        )
}
