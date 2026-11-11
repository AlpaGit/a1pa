//! What a reply draws besides text: a formula on its own lines (`math`) and a Mermaid diagram
//! (`diagram`), each as wide as it needs, scrolled sideways when the column is narrower.

use std::rc::Rc;

use gpui::{
    AnyElement, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div,
};

use super::Renderer;
use crate::components::pointer_menu::{Pointed, point_at};
use crate::markdown::diagram::{Colors, DiagramView, Flowchart};
use crate::markdown::math::{Fonts, Formula, Node};
use crate::theme::{StyledExt, TextSize, space};

impl Renderer {
    /// A formula on its own lines, in the color of the text around it (muted in a quote):
    /// centred in the column, scrolled sideways when wider than it; a right press offers to copy
    /// its TeX.
    pub(super) fn display_math(
        &mut self,
        nodes: &Rc<[Node]>,
        tex: &str,
        color: Hsla,
    ) -> AnyElement {
        self.scrollers += 1;
        let theme = &self.theme;
        // Shares of the theme's families, for the formula's element.
        let fonts = Fonts {
            math: theme.font_math.clone(),
            ui: theme.font_ui.clone(),
            mono: theme.font_mono.clone(),
        };
        // A share of the formula read once with the document.
        let formula = Formula::new(Rc::clone(nodes), true, fonts, color);
        // Shared with the right press's note: the formula's TeX, once.
        let tex = SharedString::from(tex.to_owned());
        let mut scroller = div()
            .id(("md-math", self.scrollers))
            .w_full()
            .overflow_x_scroll()
            .py(space::S1);
        // The wheel scrolls the page; only a horizontal gesture scrolls the formula.
        scroller.style().restrict_scroll_to_axis = Some(true);
        scroller
            .on_mouse_down(MouseButton::Right, move |event, _, _| {
                point_at(event.position, Pointed::Code(tex.clone()))
            })
            .child(
                div()
                    .flex()
                    .child(div().mx_auto().text_scale(TextSize::Lg).child(formula)),
            )
            .into_any_element()
    }

    /// A flowchart in a code block's panel (its language, a button that copies its source).
    pub(super) fn diagram(&mut self, chart: &Rc<Flowchart>, source: &str) -> AnyElement {
        let theme = &self.theme;
        let colors = Colors {
            text: theme.text,
            line: theme.text_muted,
            outline: theme.text_faint,
            node: theme.bg_raised,
            panel: theme.code_bg,
        };
        // A share of the chart read once with the document, and of the interface's family.
        let view = DiagramView::new(Rc::clone(chart), theme.font_ui.clone(), colors);
        let mut scroller = div()
            .id(("md-diagram", self.code_blocks))
            .w_full()
            .overflow_x_scroll()
            .px(space::S4)
            .pb(space::S4);
        // The wheel scrolls the page; only a horizontal gesture scrolls the diagram.
        scroller.style().restrict_scroll_to_axis = Some(true);
        let body = scroller
            .child(
                div()
                    .flex()
                    .child(div().mx_auto().text_scale(TextSize::Sm).child(view)),
            )
            .into_any_element();
        // Shared by the copy button and the right press's note: the source, once.
        let source = SharedString::from(source.to_owned());
        self.panel("mermaid", source, body)
    }
}
