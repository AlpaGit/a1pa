//! A file's changed lines: the code, selected and copied as a code block's is, and each line's
//! sign beside it, which stays put while the code is scrolled across and is never selected.

use std::sync::Arc;

use gpui::{
    AnyElement, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, div,
};

use super::Renderer;
use crate::markdown::model::Changes;
use crate::markdown::tint;
use crate::theme::{StyledExt, TextSize, space};

impl Renderer {
    pub(super) fn changes(&mut self, changes: &Changes) -> AnyElement {
        self.scrollers += 1;
        let ix = self.scrollers;
        // A share of the theme, read below while `self` is lent.
        let theme = Arc::clone(&self.theme);
        // Shares of the texts read once (`parse::changes`): a frame copies neither.
        let code = SharedString::from(Arc::clone(&changes.code));
        let signs = SharedString::from(Arc::clone(&changes.signs));
        let text = StyledText::new(code.clone());
        // Only the code is listed: the signs are no part of what is selected or copied.
        let selected = self.piece(&code, text.layout(), Vec::new());
        let text = text.with_highlights(tint::styles(&changes.tints, selected, &theme));
        let signs =
            StyledText::new(signs).with_highlights(tint::styles(&changes.sign_tints, None, &theme));
        let mut scroller = div()
            .id(("md-changes", ix))
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .cursor_text()
            .child(text);
        // The wheel scrolls the page; only a horizontal gesture scrolls the code.
        scroller.style().restrict_scroll_to_axis = Some(true);
        div()
            .flex()
            .w_full()
            .gap(space::S2)
            .font_family(theme.font_mono.clone())
            .text_scale(TextSize::Xs)
            // A line kept is quiet; one added or removed takes its own color (`tint`).
            .text_color(theme.text_faint)
            .whitespace_nowrap()
            .child(div().flex_none().child(signs))
            .child(scroller)
            .into_any_element()
    }
}
