//! Installed profile choices are discovered off the UI thread, only after an explicit gesture.

use std::sync::Arc;

use alpaa_engine::browser::profiles::Profile;
use alpaa_ui::{Button, ButtonVariant, Dropdown, MenuEntry, MenuItem};
use gpui::{AppContext, Context, Div, ParentElement, Styled, Task, div};

use super::{Settings, rows};
use crate::strings as s;

#[derive(Default)]
pub(super) struct State {
    profiles: Option<Vec<Profile>>,
    status: Option<String>,
    busy: bool,
    task: Option<Task<()>>,
}

impl State {
    pub fn new() -> Self {
        // Reproducible screenshot states contain labels/counts only, never a user's profiles.
        let mut state = Self::default();
        let scenario = std::env::var("A1PA_SCENARIO").ok();
        let Some(scenario) = scenario
            .as_deref()
            .filter(|s| s.starts_with("browser-import-"))
        else {
            return state;
        };
        match scenario {
            "browser-import-loading" => {
                state.busy = true;
                // Retained status belongs to this deliberately inert visual scenario.
                state.status = Some(s::browser_import_wait().to_owned());
            }
            "browser-import-empty" => {
                state.profiles = Some(Vec::new());
                // No discovery runs in the empty-state scenario.
                state.status = Some(s::browser_import_none().to_owned());
            }
            "browser-import-error" => {
                // The error fixture never opens a database or looks up a real source ID.
                state.status = Some(s::browser_import_read().to_owned());
            }
            "browser-import-protected" | "browser-import-profiles" => {
                // Two small fixed choices are owned by the demo settings, not discovered.
                state.profiles = Some(vec![
                    Profile {
                        id: "demo-browser-personal".into(),
                        label: "Browser: Personal".into(),
                    },
                    Profile {
                        id: "demo-firefox-work".into(),
                        label: "Firefox: Work".into(),
                    },
                ]);
                if scenario == "browser-import-protected" {
                    state.status = Some(
                        alpaa_engine::browser::profiles::ImportReport {
                            imported: 12,
                            protected: 4,
                            partitioned: 2,
                            rejected: 0,
                            expired: 3,
                        }
                        .message(),
                    );
                }
            }
            _ => {}
        }
        state
    }
}

impl Settings {
    pub(super) fn render_browser_import(&self, cx: &mut Context<Self>) -> Div {
        // Weak handles survive the menu, without retaining the settings or the whole window.
        let weak = cx.weak_entity();
        let choices = Dropdown::new("browser-import-cookies", s::browser_import_choose()).entries(
            move |_, cx| {
                weak.update(cx, |page, cx| {
                    // Each small menu label/ID owns its data until selection, after rendering.
                    let mut entries = page
                        .browser_import
                        .profiles
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .map(|profile| {
                            let weak = cx.weak_entity();
                            let id = profile.id.clone();
                            MenuItem::new(profile.label.clone())
                                .on_select(move |window, cx| {
                                    // Menu selection must not update its owning settings while leased.
                                    let weak = weak.clone();
                                    let id = id.clone();
                                    window.defer(cx, move |_, cx| {
                                        let _ = weak.update(cx, |page, cx| {
                                            page.import_browser_profile(id, cx)
                                        });
                                    });
                                })
                                .into()
                        })
                        .collect::<Vec<MenuEntry>>();
                    // A retained weak handle makes stale profile metadata refreshable in place.
                    let weak = cx.weak_entity();
                    entries.push(
                        MenuItem::new(s::browser_import_find())
                            .on_select(move |window, cx| {
                                // The next window turn releases this menu's settings lease first.
                                let weak = weak.clone();
                                window.defer(cx, move |_, cx| {
                                    let _ =
                                        weak.update(cx, |page, cx| page.find_browser_profiles(cx));
                                });
                            })
                            .into(),
                    );
                    entries
                })
                .unwrap_or_default()
            },
        );
        // One secondary action discovers metadata; the source choice itself imports in one gesture.
        let weak = cx.weak_entity();
        let find = Button::new("browser-find-profiles", s::browser_import_find())
            .variant(ButtonVariant::Secondary)
            .disabled(self.browser_import.busy)
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |page, cx| page.find_browser_profiles(cx));
            });
        // The profile action keeps its label at the minimum window width, below the hint.
        let mut row = rows::block(
            s::browser_import(),
            Some(s::browser_import_hint()),
            if self
                .browser_import
                .profiles
                .as_ref()
                .is_some_and(|profiles| !profiles.is_empty())
                && !self.browser_import.busy
            {
                div().flex().child(choices)
            } else {
                div().flex().child(find)
            },
            cx,
        );
        if let Some(status) = &self.browser_import.status {
            // The row owns a brief result line after this settings borrow is released.
            row = row.child(rows::hint_line(status.clone().into(), cx));
            if !self.browser_import.busy {
                // A weak observer handle lets the workspace reveal the browser without a toggle.
                let weak = cx.weak_entity();
                row = row.child(
                    Button::new("browser-import-open", s::browser_import_open())
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |_, cx| cx.emit(super::SettingsEvent::Browser));
                        }),
                );
            }
        }
        row
    }

    fn find_browser_profiles(&mut self, cx: &mut Context<Self>) {
        if self.browser_import.busy {
            return;
        }
        self.browser_import.busy = true;
        // Status is owned by settings across the asynchronous metadata lookup.
        self.browser_import.status = Some(s::browser_loading().to_owned());
        // Shared only across the background thread; discovery never touches the UI.
        let engine = Arc::clone(&self.model.read(cx).engine);
        self.browser_import.task = Some(cx.spawn(async move |weak, cx| {
            let profiles = cx
                .background_spawn(async move { engine.browser_profiles() })
                .await;
            let _ = weak.update(cx, |page, cx| {
                page.browser_import.busy = false;
                // A single empty-state line explains the direct sign-in path.
                page.browser_import.status = profiles
                    .is_empty()
                    .then(|| s::browser_import_none().to_owned());
                page.browser_import.profiles = Some(profiles);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn import_browser_profile(&mut self, id: String, cx: &mut Context<Self>) {
        if self.browser_import.busy {
            return;
        }
        // The runtime future outlives this model borrow; it owns its engine and source IDs.
        let engine = Arc::clone(&self.model.read(cx).engine);
        let owner = self.model.update(cx, |model, cx| {
            // The import belongs to a conversation even before the first message is sent.
            model
                .current
                .clone()
                .unwrap_or_else(|| model.new_conversation(cx))
        });
        self.browser_import.busy = true;
        // Owned while the import proceeds; completion replaces the same hint line.
        self.browser_import.status = Some(s::browser_import_wait().to_owned());
        self.browser_import.task = Some(cx.spawn(async move |weak, cx| {
            let result = engine.browser_import_profile(&owner, &id).await;
            let _ = weak.update(cx, |page, cx| {
                page.browser_import.busy = false;
                // A concise owned status contains counts only, no cookie or account identifiers.
                page.browser_import.status = Some(match result {
                    Ok(report) => report.message(),
                    Err(error) => error.message().to_owned(),
                });
                cx.notify();
            });
        }));
        cx.notify();
    }
}
