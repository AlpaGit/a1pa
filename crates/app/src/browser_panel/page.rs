//! Page image geometry and input share one overlay, independent of the panel toolbar.

use super::BrowserPanel;
use crate::strings as s;
use alpaa_engine::browser::interface::Command;
use alpaa_ui::{ActiveTheme, StyledExt, TextSize, space};
use gpui::{
    Context, HitboxBehavior, InteractiveElement, MouseButton, ObjectFit, ParentElement, Styled,
    StyledImage, canvas, div, img, prelude::FluentBuilder,
};
use std::{rc::Rc, sync::Arc};

impl BrowserPanel {
    pub(super) fn render_page(&self, cx: &mut Context<Self>) -> impl gpui::IntoElement + use<> {
        let muted = cx.theme().text_muted;
        // The layout callback shares only its bounds, on this UI thread.
        let bounds = Rc::clone(&self.bounds);
        let hit = Rc::clone(&self.page_hit);
        // The decoder can still paint a shared image after the latest frame changes.
        let image = self.picture.as_ref().map(|(_, _, image)| Arc::clone(image));
        div()
            .id("browser-page")
            .key_context("BrowserPage")
            // Tab is an app focus action before KeyDown is dispatched. Consume it at the
            // page boundary so both directions move DOM focus instead of the native toolbar.
            .on_action(cx.listener(|p, _: &alpaa_ui::focus::FocusNext, _, cx| {
                if let Some(page) = p.selected {
                    p.send(
                        Command::Key {
                            page,
                            // Owned by the engine command beyond this UI callback.
                            key: "Tab".to_owned(),
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|p, _: &alpaa_ui::focus::FocusPrevious, _, cx| {
                if let Some(page) = p.selected {
                    p.send(
                        Command::Key {
                            page,
                            // Owned by the engine command beyond this UI callback.
                            key: "Shift+Tab".to_owned(),
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|p, _: &crate::actions::BrowserPaste, _, cx| {
                if let Some(page) = p.selected
                    && let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                {
                    p.send(Command::Text { page, text }, cx);
                }
            }))
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .track_focus(&self.page_focus)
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
                        // The full width at each layout pass: a long sentence wraps, centered.
                        .child(
                            div().w_full().text_center().child(
                                // Shared status handles survive this render; no text buffer is
                                // copied. The user's browser asking them comes before any wait.
                                self.installation
                                    .clone()
                                    .or_else(|| self.asking.clone())
                                    .unwrap_or_else(|| {
                                        if self.busy > 0 {
                                            s::browser_wait()
                                        } else if self.selected.is_some() {
                                            s::browser_loading()
                                        } else {
                                            s::browser_empty()
                                        }
                                        .into()
                                    }),
                            ),
                        ),
                )
            })
            .child(
                div()
                    .id("browser-input")
                    .absolute()
                    .size_full()
                    .child(
                        canvas(
                            move |rect, window, _| {
                                bounds.set(rect);
                                let hitbox = window.insert_hitbox(rect, HitboxBehavior::Normal);
                                hit.set(Some(hitbox.id));
                            },
                            |_, _, _, _| {},
                        )
                        .size_full(),
                    )
                    .when(self.annotation.is_some(), |d| {
                        d.child(self.selection_outline(cx))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, event: &gpui::MouseDownEvent, window, cx| {
                            if let Some((page, x, y)) = p.page_point(event.position) {
                                if let Some(selection) = &mut p.annotation {
                                    selection.page = page;
                                    selection.start = Some((x, y));
                                    selection.region = [x, y, 1., 1.];
                                    cx.notify();
                                    cx.stop_propagation();
                                    return;
                                }
                                window.focus(&p.page_focus);
                                p.send(Command::Click { page, x, y }, cx);
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|p, event: &gpui::MouseMoveEvent, _, cx| {
                        if event.pressed_button != Some(MouseButton::Left) {
                            if let Some(selection) = &mut p.annotation {
                                selection.start = None;
                            }
                            return;
                        }
                        if let Some((_, x, y)) = p.page_point(event.position)
                            && let Some(selection) = &mut p.annotation
                            && let Some((a, b)) = selection.start
                        {
                            selection.region = [
                                a.min(x),
                                b.min(y),
                                (x - a).abs().max(1.),
                                (y - b).abs().max(1.),
                            ];
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| {
                            if let Some(selection) = &mut p.annotation {
                                selection.start = None;
                                cx.notify();
                            }
                        }),
                    )
                    .on_scroll_wheel(cx.listener(|p, event: &gpui::ScrollWheelEvent, _, cx| {
                        if let Some((page, x, y)) = p.page_point(event.position) {
                            let delta = event.delta.pixel_delta(space::S6);
                            p.send(
                                Command::Scroll {
                                    page,
                                    x,
                                    y,
                                    dx: -f64::from(f32::from(delta.x)),
                                    dy: -f64::from(f32::from(delta.y)),
                                },
                                cx,
                            );
                            cx.stop_propagation();
                        }
                    })),
            )
            .on_key_down(cx.listener(|p, event: &gpui::KeyDownEvent, _, cx| {
                let Some(page) = p.selected else {
                    return;
                };
                let stroke = &event.keystroke;
                // App shortcuts retain their action dispatch; only page text and navigation
                // keys are consumed here. Clipboard paste uses the app's clipboard API.
                if stroke.modifiers.control || stroke.modifiers.platform || stroke.modifiers.alt {
                    return;
                }
                let key = match stroke.key.as_str() {
                    "enter" => Some("Enter"),
                    "tab" => Some("Tab"),
                    "backspace" => Some("Backspace"),
                    "delete" => Some("Delete"),
                    "up" => Some("ArrowUp"),
                    "down" => Some("ArrowDown"),
                    "left" => Some("ArrowLeft"),
                    "right" => Some("ArrowRight"),
                    "home" => Some("Home"),
                    "end" => Some("End"),
                    "pageup" => Some("PageUp"),
                    "pagedown" => Some("PageDown"),
                    _ => None,
                };
                if let Some(key) = key {
                    // Owned by the runtime command, once a key.
                    p.send(
                        Command::Key {
                            page,
                            // Encoded modifiers preserve the existing host command shape.
                            key: if stroke.modifiers.shift {
                                format!("Shift+{key}")
                            } else {
                                key.to_owned()
                            },
                        },
                        cx,
                    );
                    cx.stop_propagation();
                } else if let Some(text) = &stroke.key_char {
                    // Owned by the runtime command, once a text event.
                    p.send(
                        Command::Text {
                            page,
                            text: text.clone(),
                        },
                        cx,
                    );
                    cx.stop_propagation();
                }
            }))
    }
}
