//! Native image and scoped input: the user's desktop never receives these gestures.
use super::*;
use alpaa_engine::bench::said;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Render, Styled,
    StyledImage, canvas, div, img, prelude::FluentBuilder,
};

impl Render for BenchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep only a shared decoder handle so hiding can evict the GPU image without rendering.
        self.decoded = self
            .picture
            .as_ref()
            .and_then(|(_, _, _, image)| Arc::clone(image).get_render_image(window, cx));
        let theme = cx.theme();
        let (surface, text, muted, danger) =
            (theme.bg_surface, theme.text, theme.text_muted, theme.danger);
        // The layout callback and GPU decoder need shared handles, never new pixel copies.
        let bounds = Rc::clone(&self.bounds);
        let image = self
            .picture
            .as_ref()
            .map(|(_, _, _, image)| Arc::clone(image));
        div()
            .id("bench-panel")
            .w(size::SIDE_PANEL)
            .max_w_full()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(surface)
            .text_color(text)
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(space::S2)
                    .gap(space::S2)
                    .child(div().flex_1().child(said::title()))
                    .child(
                        IconButton::new("bench-refresh", IconName::RefreshCw, said::refresh())
                            .on_click(cx.listener(|p, _, _, cx| p.poll(cx))),
                    )
                    .child(
                        IconButton::new("bench-close", IconName::X, said::close_panel())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(BenchEvent::Close))),
                    ),
            )
            .child(
                div()
                    .px(space::S3)
                    .pb(space::S2)
                    .text_scale(TextSize::Xs)
                    .text_color(muted)
                    .child(said::compatibility()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(space::S1)
                    .px(space::S2)
                    .children(self.windows.iter().map(|w| {
                        let id = w.id;
                        // An element owns its title beyond this snapshot's render borrow.
                        let title = if w.title.is_empty() {
                            said::untitled().to_owned()
                        } else {
                            w.title.clone()
                        };
                        Button::new(("bench-window", id as usize), title)
                            .variant(if self.selected == Some(id) {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.selected = Some(id);
                                p.retire(cx);
                                p.poll(cx);
                                cx.notify();
                            }))
                    })),
            )
            .when(self.waiting, |d| {
                d.child(
                    div()
                        .px(space::S3)
                        .py(space::S2)
                        .text_scale(TextSize::Sm)
                        .child(said::waiting()),
                )
            })
            .when_some(self.error.as_ref(), |d, error| {
                d.child(
                    div()
                        .px(space::S3)
                        .py(space::S2)
                        .text_scale(TextSize::Sm)
                        .text_color(danger)
                        // The error element owns these words beyond this render borrow.
                        .child(error.clone()),
                )
            })
            .child(
                div()
                    .id("bench-picture")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .track_focus(&self.focus)
                    .when_some(image, |d, image| {
                        d.child(
                            img(image)
                                .absolute()
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .when(self.picture.is_none(), |d| {
                        d.child(
                            div()
                                .absolute()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .p(space::S4)
                                .text_scale(TextSize::Sm)
                                .text_color(muted)
                                .child(if !self.available {
                                    said::unavailable()
                                } else if self.busy || self.selected.is_some() {
                                    said::loading()
                                } else {
                                    said::empty()
                                }),
                        )
                    })
                    .child(
                        div()
                            .id("bench-input")
                            .absolute()
                            .size_full()
                            .child(
                                canvas(move |rect, _, _| bounds.set(rect), |_, _, _, _| {})
                                    .size_full(),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, event: &gpui::MouseDownEvent, window, cx| {
                                    if let Some((target, x, y)) = p.point(event.position) {
                                        window.focus(&p.focus);
                                        p.send(
                                            Command::Click {
                                                window: target,
                                                x,
                                                y,
                                            },
                                            cx,
                                        );
                                        cx.stop_propagation();
                                    }
                                }),
                            ),
                    )
                    .on_key_down(cx.listener(|p, event: &gpui::KeyDownEvent, _, cx| {
                        let Some(window) = p.selected else { return };
                        let stroke = &event.keystroke;
                        if stroke.modifiers.control
                            || stroke.modifiers.platform
                            || stroke.modifiers.alt
                        {
                            return;
                        }
                        let key = match stroke.key.as_str() {
                            "enter" => Some("Enter"),
                            "backspace" => Some("Backspace"),
                            "delete" => Some("Delete"),
                            "up" => Some("Up"),
                            "down" => Some("Down"),
                            "left" => Some("Left"),
                            "right" => Some("Right"),
                            "home" => Some("Home"),
                            "end" => Some("End"),
                            _ => None,
                        };
                        if let Some(key) = key {
                            // The queued command owns this key until the previous action finishes.
                            p.send(
                                Command::Key {
                                    window,
                                    key: key.to_owned(),
                                },
                                cx,
                            );
                            cx.stop_propagation();
                        } else if let Some(text) = &stroke.key_char {
                            // Text crosses the runtime boundary once per input event.
                            p.send(
                                Command::Text {
                                    window,
                                    text: text.clone(),
                                },
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })),
            )
            .when(self.selected.is_some(), |d| {
                d.child(
                    div()
                        .p(space::S2)
                        .flex()
                        .flex_wrap()
                        .gap(space::S1)
                        // The editor entity is shared with the existing field, never cloned as text.
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .bg(surface)
                                .rounded(radius::SM)
                                .child(self.text.clone()),
                        )
                        .child(
                            Button::new("bench-type", said::type_text())
                                .on_click(cx.listener(|p, _, _, cx| p.insert(cx))),
                        )
                        .child(
                            Button::new("bench-window-close", said::close_window())
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    if let Some(window) = p.selected {
                                        p.send(Command::Close { window }, cx);
                                    }
                                })),
                        ),
                )
            })
            .when(self.selected.is_some(), |d| {
                d.child(
                    div()
                        .px(space::S2)
                        .pb(space::S2)
                        .flex()
                        .gap(space::S1)
                        // The same field entity owns its text across renders.
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(radius::SM)
                                .child(self.key.clone()),
                        )
                        .child(
                            Button::new("bench-key", said::send_key())
                                .variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|p, _, _, cx| p.send_key(cx))),
                        ),
                )
            })
    }
}
