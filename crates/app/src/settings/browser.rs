//! Browser defaults apply on opening a page; changing them never navigates an existing tab.

use alpaa_engine::config::Config;
use alpaa_engine::setting_list::Setting;
use alpaa_ui::{Dropdown, MenuEntry, MenuItem, Switch};
use gpui::{Context, Div, IntoElement, ParentElement, prelude::FluentBuilder};

use super::{Settings, rows};
use crate::strings as s;

const SEARCHES: &[(&str, &str)] = &[
    ("DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    ("Google", "https://www.google.com/search?q=%s"),
    ("Bing", "https://www.bing.com/search?q=%s"),
    ("Brave", "https://search.brave.com/search?q=%s"),
    ("Kagi", "https://kagi.com/search?q=%s"),
    ("Ecosia", "https://www.ecosia.org/search?q=%s"),
];

impl Settings {
    pub(super) fn render_browser(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        let prefs = &config.browser;
        // Menu entries keep a weak settings handle, without retaining the page or its model.
        let weak = cx.weak_entity();
        let frame_rate = Dropdown::new("browser-frame-rate", prefs.frame_rate().to_string())
            .entries(move |_, _| {
                [30, 60]
                    .into_iter()
                    .map(|fps| {
                        let weak = weak.clone();
                        MenuItem::new(fps.to_string())
                            .on_select(move |_, cx| {
                                weak.update(cx, |p, cx| {
                                    p.model
                                        .read(cx)
                                        .engine
                                        .set_config(|c| c.browser.set_frame_rate(fps))
                                })
                                .ok();
                            })
                            .into()
                    })
                    .collect::<Vec<MenuEntry>>()
            });
        // Counted engine handles outlive this render's configuration borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let clicks = Switch::new("browser-record-clicks", prefs.record_clicks()).on_toggle(
            move |on, _, _| engine.set_config(|c| c.browser.set_bool("record_clicks", *on, false)),
        );
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let keys =
            Switch::new("browser-record-keys", prefs.record_keys()).on_toggle(move |on, _, _| {
                engine.set_config(|c| c.browser.set_bool("record_keys", *on, false))
            });
        // Counted engine handle: the switch survives this configuration snapshot's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let links =
            Switch::new("browser-links", prefs.integrated_links()).on_toggle(move |on, _, _| {
                engine.set_config(|c| c.browser.set_bool("integrated_links", *on, false));
            });
        let weak = cx.weak_entity();
        let viewport = Dropdown::new(
            "browser-viewport",
            if prefs.viewport().is_some() {
                s::browser_fixed()
            } else {
                s::browser_fill()
            },
        )
        .entries(move |_, _| {
            [false, true]
                .into_iter()
                .map(|fixed| {
                    // A weak page handle is retained by this menu choice.
                    let weak = weak.clone();
                    MenuItem::new(if fixed {
                        s::browser_fixed()
                    } else {
                        s::browser_fill()
                    })
                    .on_select(move |window, cx| {
                        // Retain a weak handle until the menu releases its owning view.
                        let weak = weak.clone();
                        window.defer(cx, move |_, cx| {
                            let _ = weak.update(cx, |page, cx| page.set_browser_fixed(fixed, cx));
                        });
                    })
                    .into()
                })
                .collect::<Vec<MenuEntry>>()
        });
        // Counted handles to the engine outlive the model borrow and each control's callback.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let agents = Switch::new("browser-agents", prefs.agents()).on_toggle(move |on, _, _| {
            engine.set_config(|c| c.browser.set_bool("agents", *on, true))
        });
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let floating =
            Switch::new("browser-preview", prefs.floating()).on_toggle(move |on, _, _| {
                engine.set_config(|c| c.browser.set_bool("floating", *on, true))
            });
        let weak = cx.weak_entity();
        let appearance = Dropdown::new(
            "browser-appearance",
            match prefs.appearance() {
                "dark" => s::browser_dark(),
                "light" => s::browser_light(),
                _ => s::browser_system(),
            },
        )
        .entries(move |_, _| {
            [
                ("", s::browser_system()),
                ("light", s::browser_light()),
                ("dark", s::browser_dark()),
            ]
            .into_iter()
            .map(|(scheme, label)| {
                // Counted weak handle per menu choice, so a menu never keeps its page alive.
                let weak = weak.clone();
                MenuItem::new(label)
                    .on_select(move |_, cx| {
                        weak.update(cx, |p, cx| {
                            p.model
                                .read(cx)
                                .engine
                                .set_config(|c| c.browser.set_text("appearance", scheme, ""))
                        })
                        .ok();
                    })
                    .into()
            })
            .collect::<Vec<MenuEntry>>()
        });
        let weak = cx.weak_entity();
        let search = Dropdown::new(
            "browser-search",
            SEARCHES
                .iter()
                .find(|(_, url)| *url == prefs.search())
                .map_or(s::browser_search(), |(name, _)| *name),
        )
        .entries(move |_, _| {
            SEARCHES
                .iter()
                .map(|(name, url)| {
                    let weak = weak.clone();
                    MenuItem::new(*name)
                        .on_select(move |_, cx| {
                            weak.update(cx, |p, cx| {
                                p.model.read(cx).engine.set_config(|c| {
                                    c.browser.set_text("search", url, SEARCHES[0].1)
                                });
                                p.browser_fields
                                    .search
                                    .update(cx, |field, cx| field.set_text(*url, cx));
                            })
                            .ok();
                        })
                        .into()
                })
                .collect::<Vec<MenuEntry>>()
        });
        // Small fixed card, built once per render with the same row primitive as all settings.
        self.tagged(
            Setting::Browser,
            rows::card(
                Some(s::browser_title()),
                vec![
                    rows::row(
                        s::browser_agents(),
                        Some(s::browser_agents_hint()),
                        agents,
                        cx,
                    )
                    .into_any_element(),
                    rows::row(s::browser_preview(), None, floating, cx).into_any_element(),
                    rows::row(
                        s::browser_links(),
                        Some(s::browser_integrated_hint()),
                        links,
                        cx,
                    )
                    .into_any_element(),
                    rows::row(s::browser_viewport(), None, viewport, cx).into_any_element(),
                    gpui::div()
                        .when(prefs.viewport().is_some(), |d| {
                            d.child(rows::row(
                                s::browser_width(),
                                None,
                                self.browser_input(&self.browser_fields.width, cx),
                                cx,
                            ))
                            .child(rows::row(
                                s::browser_height(),
                                None,
                                self.browser_input(&self.browser_fields.height, cx),
                                cx,
                            ))
                        })
                        .into_any_element(),
                    rows::row(
                        s::browser_zoom(),
                        Some(s::browser_zoom_hint()),
                        self.browser_input(&self.browser_fields.zoom, cx),
                        cx,
                    )
                    .into_any_element(),
                    rows::row(s::browser_page_appearance(), None, appearance, cx)
                        .into_any_element(),
                    rows::row(s::browser_search(), None, search, cx).into_any_element(),
                    rows::row(
                        s::browser_custom_search(),
                        Some(s::browser_search_hint()),
                        self.browser_input(&self.browser_fields.search, cx),
                        cx,
                    )
                    .into_any_element(),
                    rows::row(s::browser_frame_rate(), None, frame_rate, cx).into_any_element(),
                    rows::row(s::browser_record_clicks(), None, clicks, cx).into_any_element(),
                    rows::row(s::browser_record_keys(), None, keys, cx).into_any_element(),
                    self.render_browser_import(cx).into_any_element(),
                ],
                cx,
            ),
        )
    }
}
