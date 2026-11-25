//! The native chrome stays quiet; the page is a GPUI image and input travels through CDP.

use std::sync::Arc;

use alpaa_engine::browser::interface::Command;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Dropdown, IconButton, IconName, MenuEntry, MenuItem,
    OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::{BrowserEvent, BrowserPanel};
use crate::strings as s;

impl BrowserPanel {
    fn zoom_by(&mut self, change: f64, cx: &mut Context<Self>) {
        if let Some(page) = self.selected {
            self.send(Command::ZoomBy { page, change }, cx);
        }
    }

    /// The page's own zoom a step in or out, as Cmd/Ctrl and the plus or minus key do (the
    /// wheel with Cmd/Ctrl held over the page).
    pub(crate) fn zoom_step(&mut self, up: bool, cx: &mut Context<Self>) {
        self.zoom_by(if up { 0.25 } else { -0.25 }, cx);
    }

    /// Which browser serves, once one has: the choice between the user's own and a1pa's when
    /// the user's listens, else a quiet word for a1pa's.
    fn render_serving(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use alpaa_engine::browser::Serving;
        let user = match self.serving {
            Serving::Idle => return None,
            Serving::Asking(_) | Serving::User(_) => true,
            Serving::Own(_) => false,
        };
        let Some(yours) = self.yours.clone() else {
            // a1pa's own, no browser of the user's listening: nothing to choose.
            return Some(
                div()
                    .text_scale(TextSize::Xs)
                    .text_color(cx.theme().text_muted)
                    .child(s::browser_own())
                    .into_any_element(),
            );
        };
        // A weak handle for the menu's choices, which never keep the panel alive.
        let weak = cx.weak_entity();
        // Shared words (counts), as the menu's labels too.
        let value = if user {
            yours.clone()
        } else {
            s::browser_own().into()
        };
        let choices = Dropdown::new("browser-serving", value)
            .max_width(size::SIDE_PANEL / 2.)
            .entries(move |_, _| {
                [
                    (true, yours.clone(), s::browser_yours_detail()),
                    (false, s::browser_own().into(), s::browser_own_detail()),
                ]
                .into_iter()
                .map(
                    |(choice, label, detail): (bool, gpui::SharedString, &str)| {
                        // One weak handle per choice, made when the menu opens.
                        let weak = weak.clone();
                        MenuItem::new(label)
                            .detail(detail)
                            .checked(choice == user)
                            .on_select(move |window, cx| {
                                // The panel is updated once the menu lets go of it.
                                let weak = weak.clone();
                                window.defer(cx, move |_, cx| {
                                    let _ = weak.update(cx, |p, cx| p.choose(choice, cx));
                                });
                            })
                            .into()
                    },
                )
                .collect::<Vec<MenuEntry>>()
            });
        Some(choices.into_any_element())
    }
}

impl Render for BrowserPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired.drain(..) {
            if self
                .picture
                .as_ref()
                .is_some_and(|(_, _, current)| current.id() == image.id())
            {
                continue;
            }
            // The old frame leaves both GPUI's decoded asset cache and the GPU after painting.
            let decoded = Arc::clone(&image).get_render_image(window, cx);
            // A weak handle lets a returning frame retain its shared content-addressed asset.
            let panel = cx.weak_entity();
            cx.defer(move |cx| {
                if panel
                    .read_with(cx, |p, _| {
                        p.picture.as_ref().map(|(_, _, current)| current.id())
                    })
                    .ok()
                    .flatten()
                    == Some(image.id())
                {
                    return;
                }
                image.remove_asset(cx);
                if let Some(decoded) = decoded {
                    cx.drop_image(decoded, None);
                }
            });
        }
        if !self.open {
            return gpui::Empty.into_any_element();
        }
        let theme = cx.theme();
        let (surface, muted, text, active, danger) = (
            theme.bg_surface,
            theme.text_muted,
            theme.text,
            theme.bg_active,
            theme.danger,
        );
        let controlled = self.tab().is_some_and(|t| t.controlled);
        div()
            .id("browser-panel")
            .key_context("BrowserPanel")
            .on_action(
                cx.listener(|p, _: &crate::actions::BrowserAddress, window, cx| {
                    p.focus_address(window, cx)
                }),
            )
            .on_action(
                cx.listener(|p, _: &crate::actions::BrowserReload, _, cx| p.act("reload", cx)),
            )
            .on_action(
                cx.listener(|p, _: &crate::actions::BrowserZoomIn, _, cx| p.zoom_by(0.25, cx)),
            )
            .on_action(
                cx.listener(|p, _: &crate::actions::BrowserZoomOut, _, cx| p.zoom_by(-0.25, cx)),
            )
            .on_action(
                cx.listener(|p, _: &crate::actions::BrowserZoomReset, _, cx| p.zoom_by(0., cx)),
            )
            // Back and forward, from its keys (Alt+Left, Back) while it has the focus and from
            // the mouse's side buttons over it: through its pages, not the conversations.
            .on_action(cx.listener(|p, _: &crate::actions::NavigateBack, _, cx| p.act("back", cx)))
            .on_action(
                cx.listener(|p, _: &crate::actions::NavigateForward, _, cx| p.act("forward", cx)),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|p, _, _, cx| {
                    p.act("back", cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|p, _, _, cx| {
                    p.act("forward", cx);
                    cx.stop_propagation();
                }),
            )
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .bg(surface)
            .child(self.render_proposals(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .px(space::S3)
                    .py(space::S2)
                    .child(
                        div()
                            .flex_1()
                            .text_scale(TextSize::Sm)
                            .child(s::browser_title()),
                    )
                    .children(self.render_serving(cx))
                    .child(
                        IconButton::new("browser-new", IconName::Plus, s::browser_new()).on_click(
                            cx.listener(|p, _, window, cx| {
                                // A real blank tab, so refresh cannot select the old one again while typing.
                                if p.owner.is_none() {
                                    p.owner =
                                        Some(p.model.update(cx, |m, cx| m.new_conversation(cx)));
                                }
                                p.send(
                                    Command::Open {
                                        url: "about:blank".to_owned(),
                                    },
                                    cx,
                                );
                                p.focus_address(window, cx);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        IconButton::new("browser-panel-close", IconName::X, s::close())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(BrowserEvent::Close))),
                    ),
            )
            .when(!self.tabs.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::S1)
                        .px(space::S2)
                        .pb(space::S2)
                        .children(self.tabs.iter().map(|tab| {
                            let n = tab.number;
                            // Owned by the tab's element, borrowed data cannot survive this render pass.
                            let title = if tab.title.is_empty() {
                                tab.url.clone()
                            } else {
                                tab.title.clone()
                            };
                            div()
                                .id(("browser-tab", n as usize))
                                .min_w_0()
                                .max_w(size::SIDE_PANEL / 2.)
                                .flex()
                                .items_center()
                                .rounded(radius::SM)
                                .when(self.selected == Some(n), |d| d.bg(active))
                                .child(
                                    Button::new(("browser-select", n as usize), title)
                                        .variant(ButtonVariant::Ghost)
                                        .on_click(cx.listener(move |p, _, _, cx| {
                                            p.selected = Some(n);
                                            p.refresh(cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    IconButton::new(
                                        ("browser-tab-close", n as usize),
                                        IconName::X,
                                        s::browser_close_tab(),
                                    )
                                    .on_click(cx.listener(
                                        move |p, _, _, cx| {
                                            // Owned by the runtime command, once a click.
                                            p.send(
                                                Command::Act {
                                                    page: n,
                                                    action: "close".to_owned(),
                                                },
                                                cx,
                                            );
                                        },
                                    )),
                                )
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .px(space::S2)
                    .pb(space::S2)
                    .child(
                        IconButton::new("browser-back", IconName::ChevronLeft, s::browser_back())
                            .shortcut("alt-left")
                            .on_click(cx.listener(|p, _, _, cx| p.act("back", cx))),
                    )
                    .child(
                        IconButton::new(
                            "browser-forward",
                            IconName::ChevronRight,
                            s::browser_forward(),
                        )
                        .shortcut("alt-right")
                        .on_click(cx.listener(|p, _, _, cx| p.act("forward", cx))),
                    )
                    .child(
                        IconButton::new("browser-reload", IconName::RefreshCw, s::browser_reload())
                            .on_click(cx.listener(|p, _, _, cx| p.act("reload", cx))),
                    )
                    // Entity handles share the existing editor; no text is copied while painting.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(space::S2)
                            .py(space::S1)
                            .bg(active)
                            .rounded(radius::SM)
                            .child(self.address.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .px(space::S2)
                    .pb(space::S2)
                    .child(
                        IconButton::new("browser-zoom-out", IconName::Minus, s::browser_zoom_out())
                            .on_click(cx.listener(|p, _, _, cx| p.zoom_by(-0.25, cx))),
                    )
                    .child(
                        Button::new(
                            "browser-zoom-reset",
                            alpaa_engine::browser::said::zoom_percent(
                                self.tab().map_or(1., |tab| tab.zoom),
                            ),
                        )
                        .tooltip(s::browser_zoom_reset())
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|p, _, _, cx| p.zoom_by(0., cx))),
                    )
                    .child(
                        IconButton::new("browser-zoom-in", IconName::Plus, s::browser_zoom_in())
                            .on_click(cx.listener(|p, _, _, cx| p.zoom_by(0.25, cx))),
                    )
                    .child(
                        Button::new(
                            "browser-scheme",
                            match self.tab().map_or(0, |tab| tab.appearance) {
                                1 => s::browser_light(),
                                2 => s::browser_dark(),
                                _ => s::browser_system(),
                            },
                        )
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|p, _, _, cx| {
                            if let Some(page) = p.selected {
                                p.send(Command::CycleAppearance { page }, cx);
                            }
                        })),
                    )
                    .when(self.selected.is_some(), |d| {
                        d.child(
                            IconButton::new(
                                "browser-annotate",
                                IconName::Pencil,
                                s::browser_annotate(),
                            )
                            .disabled(self.picture.is_none())
                            .on_click(
                                cx.listener(|p, _, window, cx| p.begin_annotation(window, cx)),
                            ),
                        )
                    }),
            )
            .when_some(self.error.as_ref(), |d, error| {
                d.child(
                    div()
                        .px(space::S3)
                        .py(space::S2)
                        .text_scale(TextSize::Sm)
                        .text_color(danger)
                        .child(error.clone()),
                )
            })
            .child(self.render_page(cx))
            .when(self.annotation.is_some(), |d| {
                d.child(self.annotation_controls(cx))
            })
            .when_some(self.selected, |d, page| {
                d.child(
                    Button::new(
                        "browser-record",
                        if self.tab().is_some_and(|t| t.recording) {
                            s::browser_record_stop()
                        } else {
                            s::browser_record()
                        },
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.send(
                            Command::Record {
                                page,
                                active: !p.tab().is_some_and(|t| t.recording),
                            },
                            cx,
                        )
                    })),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .px(space::S3)
                    .py(space::S2)
                    .text_scale(TextSize::Xs)
                    .text_color(muted)
                    .child(div().flex_1().min_w_0().child(OneLine::new(if controlled {
                        s::browser_user()
                    } else if self.tab().is_some_and(|t| t.loading) {
                        s::browser_loading()
                    } else {
                        s::browser_shared()
                    })))
                    .when(self.selected.is_some(), |d| {
                        d.child(
                            Button::new(
                                "browser-control",
                                if controlled {
                                    s::browser_release()
                                } else {
                                    s::browser_take()
                                },
                            )
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|p, _, _, cx| {
                                if let Some(tab) = p.tab() {
                                    p.send(
                                        Command::Control {
                                            page: tab.number,
                                            take: !tab.controlled,
                                        },
                                        cx,
                                    );
                                }
                            })),
                        )
                    }),
            )
            .text_color(text)
            .into_any_element()
    }
}
