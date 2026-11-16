//! Region selection stays in page coordinates, so its capture matches a scaled screencast.

use super::BrowserPanel;
use crate::strings as s;
use alpaa_engine::browser::interface::Command;
use alpaa_ui::{Button, ButtonVariant, TextArea, TextAreaEvent, TextSize, space};
use gpui::{
    AppContext, Context, Div, Entity, Focusable, ParentElement, Styled, Subscription, Window, div,
};

pub(super) struct Selection {
    pub page: u32,
    pub region: [f64; 4],
    pub start: Option<(f64, f64)>,
    pub viewport: (u32, u32),
    note: Entity<TextArea>,
    _subscription: Subscription,
}

impl BrowserPanel {
    pub(super) fn selection_outline(&self, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        use alpaa_ui::{ActiveTheme, radius, size};
        let region = self.annotation.as_ref().map(|s| s.region);
        let dimensions = self.tab().map(|t| (t.picture.width, t.picture.height));
        let color = cx.theme().focus_ring;
        let backing = cx.theme().bg_surface;
        gpui::canvas(
            |_, _, _| {},
            move |bounds: gpui::Bounds<gpui::Pixels>, _, window, _| {
                let (Some([x, y, w, h]), Some((pw, ph))) = (region, dimensions) else {
                    return;
                };
                if pw <= 0. || ph <= 0. {
                    return;
                }
                let width = f64::from(f32::from(bounds.size.width));
                let height = f64::from(f32::from(bounds.size.height));
                let scale = (width / pw).min(height / ph);
                let selected = gpui::Bounds::new(
                    bounds.origin
                        + gpui::point(
                            gpui::px(((width - pw * scale) / 2. + x * scale) as f32),
                            gpui::px(((height - ph * scale) / 2. + y * scale) as f32),
                        ),
                    gpui::size(gpui::px((w * scale) as f32), gpui::px((h * scale) as f32)),
                );
                // A second theme neutral keeps a selected region visible on any web page.
                window.paint_quad(gpui::quad(
                    selected,
                    gpui::Corners::all(radius::SM),
                    gpui::transparent_black(),
                    gpui::Edges::all(size::RING * 2.),
                    backing,
                    gpui::BorderStyle::Solid,
                ));
                window.paint_quad(gpui::quad(
                    selected,
                    gpui::Corners::all(radius::SM),
                    gpui::transparent_black(),
                    gpui::Edges::all(size::RING),
                    color,
                    gpui::BorderStyle::Solid,
                ));
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
    pub(super) fn begin_annotation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab() else {
            return;
        };
        let (page, width, height) = (tab.number, tab.picture.width, tab.picture.height);
        if width <= 0. || height <= 0. {
            return;
        }
        let note = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::browser_annotation_note)
                .min_lines(1)
                .max_lines(3)
                .text_size(TextSize::Sm)
        });
        let subscription = cx.subscribe(&note, |p, _, event, cx| {
            if matches!(event, TextAreaEvent::Submit) {
                p.attach_annotation(cx);
            }
        });
        window.focus(&note.focus_handle(cx));
        self.annotation = Some(Selection {
            page,
            region: [0., 0., width, height],
            start: None,
            viewport: (width.round() as u32, height.round() as u32),
            note,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn attach_annotation(&mut self, cx: &mut Context<Self>) {
        let Some(selection) = &self.annotation else {
            return;
        };
        let [x, y, width, height] = selection.region;
        let page = selection.page;
        // Owned by the durable attachment command; the editor remains intact on failure.
        let note = selection.note.read(cx).text().to_owned();
        self.send(
            Command::Annotate {
                page,
                x,
                y,
                width,
                height,
                note,
            },
            cx,
        );
    }

    pub(super) fn annotation_controls(&self, cx: &mut Context<Self>) -> Div {
        let mut content = div().flex().flex_col().gap(space::S2).p(space::S2);
        if let Some(selection) = &self.annotation {
            content = content
                .child(s::browser_annotation_hint())
                // An entity handle shares this editor until its annotation is attached.
                .child(selection.note.clone())
                .child(
                    div()
                        .flex()
                        .gap(space::S2)
                        .child(
                            Button::new(
                                "browser-annotation-attach",
                                s::browser_annotation_attach(),
                            )
                            .on_click(cx.listener(|p, _, _, cx| p.attach_annotation(cx))),
                        )
                        .child(
                            Button::new("browser-annotation-cancel", s::close())
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.annotation = None;
                                    cx.notify();
                                })),
                        ),
                );
        }
        content
    }
}
