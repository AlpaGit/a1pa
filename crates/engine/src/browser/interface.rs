//! The native panel and the agents use the very same tabs. The panel reads only the latest
//! frame: a slow window never queues images or holds the browser's event reader.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::answer::{Tab, Tabs};
pub use super::preferences::search_query;
pub(super) use super::presentation::{Presentation, appearance_number};
use super::{Browser, CdpError};

/// Copied between the event reader and a window's snapshot, across threads. The JPEG itself
/// is shared, never copied for a snapshot.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub serial: u64,
    pub jpeg: Option<Arc<Vec<u8>>>,
    pub width: f64,
    pub height: f64,
}

/// Copied for the window, whose lifetime is independent of the browser's tab lock.
#[derive(Clone, Debug)]
pub struct TabView {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub controlled: bool,
    pub recording: bool,
    pub zoom: f64,
    pub appearance: u8,
    pub picture: Picture,
}

/// Owned at the command boundary: text must survive the UI callback and reach the runtime.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Command {
    Open {
        url: String,
    },
    Navigate {
        page: u32,
        url: String,
    },
    Act {
        page: u32,
        action: String,
    },
    Control {
        page: u32,
        take: bool,
    },
    Show {
        page: u32,
        viewer: String,
        visible: bool,
    },
    Click {
        page: u32,
        x: f64,
        y: f64,
    },
    Scroll {
        page: u32,
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Text {
        page: u32,
        text: String,
    },
    Key {
        page: u32,
        key: String,
    },
    Viewport {
        page: u32,
        width: u32,
        height: u32,
    },
    Zoom {
        page: u32,
        factor: f64,
    },
    ZoomBy {
        page: u32,
        change: f64,
    },
    Appearance {
        page: u32,
        scheme: String,
    },
    CycleAppearance {
        page: u32,
    },
    Annotate {
        page: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        note: String,
    },
    Record {
        page: u32,
        active: bool,
    },
    /// The user's choice of browser: their own (`user`), else a1pa's (`Browser::choose`).
    Use {
        user: bool,
    },
}

/// Owned wire snapshot for remote interfaces. A JPEG is included only for the selected page
/// when its serial differs from the one the client already has.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WireTab {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub controlled: bool,
    #[serde(default)]
    pub recording: bool,
    pub zoom: f64,
    pub appearance: u8,
    pub serial: u64,
    pub width: f64,
    pub height: f64,
    pub jpeg: Option<String>,
}

impl Tabs {
    pub fn snapshot(&self, owner: &str) -> Vec<TabView> {
        let mut open = self.open.lock();
        Self::prune(&mut open);
        // Allocated once per look: only this conversation's small list, no historical frames.
        open.iter()
            .filter(|t| t.owner == owner)
            .map(|t| {
                let shown = t.presentation.lock();
                TabView {
                    number: t.n,
                    // Owned: the snapshot outlives the tab's presentation guard.
                    title: shown.title.clone(),
                    url: shown.url.clone(),
                    loading: shown.loading,
                    controlled: t.controlled.load(std::sync::atomic::Ordering::Acquire),
                    recording: shown.recording.is_some() || shown.saving_recording,
                    zoom: shown.zoom,
                    appearance: shown.appearance,
                    picture: shown.picture.clone(),
                }
            })
            .collect()
    }
}

impl Browser {
    pub async fn command(
        &self,
        tabs: &Tabs,
        owner: &str,
        command: Command,
    ) -> Result<(), CdpError> {
        let command = match command {
            Command::Open { url } => Command::Open {
                url: super::address::resolve(&url, self.preferences.read().search()),
            },
            Command::Navigate { page, url } => Command::Navigate {
                page,
                url: super::address::resolve(&url, self.preferences.read().search()),
            },
            other => other,
        };
        if let Command::Open { url } = command {
            self.open_for(tabs, owner, &url, None).await?;
            return Ok(());
        }
        let n = match &command {
            Command::Open { .. } => unreachable!(),
            Command::Navigate { page, .. }
            | Command::Act { page, .. }
            | Command::Control { page, .. }
            | Command::Show { page, .. }
            | Command::Click { page, .. }
            | Command::Scroll { page, .. }
            | Command::Text { page, .. }
            | Command::Key { page, .. }
            | Command::Viewport { page, .. }
            | Command::Zoom { page, .. }
            | Command::ZoomBy { page, .. }
            | Command::CycleAppearance { page }
            | Command::Appearance { page, .. } => *page,
            Command::Record { page, .. } => *page,
            Command::Annotate { .. } => {
                return Err(CdpError::Said(
                    "Annotations are joined by the engine.".into(),
                ));
            }
            Command::Use { user } => return self.choose(tabs, *user).await,
        };
        let Some(tab) = tabs.of(owner, n) else {
            // An interface that stops showing a page already gone (a browser let go of, a tab
            // the user closed) has nothing left to stop.
            if matches!(command, Command::Show { visible: false, .. }) {
                return Ok(());
            }
            // Owned: an error crosses the runtime boundary.
            return Err(CdpError::Said(format!("No page {n} in this chat.")));
        };
        // Taking control waits for the current action; once returned no agent action is running.
        let mut elements = tab.elements.lock().await;
        match command {
            Command::Control { take, .. } => {
                tab.controlled
                    .store(take, std::sync::atomic::Ordering::Release);
                if !take {
                    tab.released.notify_waiters();
                }
            }
            Command::Show {
                viewer, visible, ..
            } => self.show(&tab, viewer, visible).await?,
            Command::Navigate { url, .. } => self.navigate(&tab.page, &url).await?,
            Command::Record { active, .. } => self.record(&tab, active).await?,
            Command::Act { action, .. } => {
                if action == "close" {
                    self.finish_recording(&tab).await?;
                    tabs.open.lock().retain(|t| !Arc::ptr_eq(t, &tab));
                    tab.controlled
                        .store(false, std::sync::atomic::Ordering::Release);
                    tab.released.notify_waiters();
                    self.close(&tab.page).await?;
                } else {
                    self.navigation(&tab.page, &action).await?;
                }
            }
            Command::Click { x, y, .. } => self.click(&tab.page, x, y).await?,
            Command::Scroll { x, y, dx, dy, .. } => {
                self.on(
                    &tab.page,
                    "Input.dispatchMouseEvent",
                    json!({
                        "type":"mouseWheel", "x":x, "y":y, "deltaX":dx, "deltaY":dy
                    }),
                )
                .await?;
            }
            Command::Text { text, .. } => self.type_text(&tab.page, &text).await?,
            Command::Key { key, .. } => self.key(&tab.page, &key).await?,
            Command::Viewport { width, height, .. } => {
                self.on(
                    &tab.page,
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width":width, "height":height, "deviceScaleFactor":1, "mobile":false
                    }),
                )
                .await?;
            }
            Command::Zoom { factor, .. } => {
                self.set_tab_zoom(&tab, factor).await?;
            }
            Command::ZoomBy { change, .. } => {
                if !change.is_finite() {
                    return Err(CdpError::Said("Invalid page zoom change.".into()));
                }
                let factor = if change == 0. {
                    1.
                } else {
                    (tab.presentation.lock().zoom + change).clamp(0.25, 5.)
                };
                self.set_tab_zoom(&tab, factor).await?;
            }
            Command::Appearance { scheme, .. } => {
                let appearance = appearance_number(&scheme)
                    .ok_or_else(|| CdpError::Said("Invalid page appearance.".into()))?;
                self.set_tab_appearance(&tab, appearance).await?;
            }
            Command::CycleAppearance { .. } => {
                let appearance = (tab.presentation.lock().appearance + 1) % 3;
                self.set_tab_appearance(&tab, appearance).await?;
            }
            Command::Open { .. } | Command::Annotate { .. } | Command::Use { .. } => {
                unreachable!()
            }
        }
        elements.clear();
        Ok(())
    }

    async fn show(&self, tab: &Tab, viewer: String, visible: bool) -> Result<(), CdpError> {
        let was = !tab.presentation.lock().viewers.is_empty();
        // Keep an owned rollback identifier while CDP can fail or disconnect.
        let rollback = viewer.clone();
        if visible {
            // The set owns the command's identifier, without another copy.
            tab.presentation
                .lock()
                .viewers
                .insert(viewer, tokio::time::Instant::now() + super::viewers::LEASE);
        } else {
            tab.presentation.lock().viewers.remove(&viewer);
        }
        let showing = !tab.presentation.lock().viewers.is_empty();
        if !showing {
            // No interface can return control after its view is gone. Releasing here also
            // covers explicit on_release cleanup, which leaves no lease for expiry to find.
            tab.controlled
                .store(false, std::sync::atomic::Ordering::Release);
            tab.released.notify_waiters();
        }
        if showing == was
            || tab
                .presentation
                .lock()
                .recording
                .as_ref()
                .is_some_and(super::recording::Capture::running)
        {
            return Ok(());
        }
        if showing {
            if let Err(why) = self.screencast(tab, true).await {
                tab.presentation.lock().viewers.remove(&rollback);
                return Err(why);
            }
            let info = self
                .eval(&tab.page, "({title:document.title,url:location.href})")
                .await?;
            let mut shown = tab.presentation.lock();
            // Owned once on showing: these values outlive CDP's response.
            shown.title = info
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            shown.url = info
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
        } else {
            if let Err(why) = self.screencast(tab, false).await {
                tab.presentation.lock().viewers.insert(
                    rollback,
                    tokio::time::Instant::now() + super::viewers::LEASE,
                );
                return Err(why);
            }
        }
        Ok(())
    }

    pub(super) async fn screencast(&self, tab: &Tab, visible: bool) -> Result<(), CdpError> {
        if visible {
            self.on(&tab.page,"Page.startScreencast",json!({"format":"jpeg","quality":80,"maxWidth":1600,"maxHeight":1200,"everyNthFrame":1})).await?;
        } else {
            self.on(&tab.page, "Page.stopScreencast", json!({})).await?;
        }
        Ok(())
    }

    pub(super) async fn navigation(
        &self,
        page: &super::Page,
        action: &str,
    ) -> Result<(), CdpError> {
        match action {
            "reload" => {
                self.on(page, "Page.reload", json!({})).await?;
            }
            "back" | "forward" => {
                let history = self
                    .on(page, "Page.getNavigationHistory", json!({}))
                    .await?;
                if let Some(at) = history.get("currentIndex").and_then(Value::as_i64) {
                    let next = if action == "back" { at - 1 } else { at + 1 };
                    if let Some(id) = usize::try_from(next)
                        .ok()
                        .and_then(|at| history.get("entries")?.get(at)?.get("id"))
                    {
                        self.on(page, "Page.navigateToHistoryEntry", json!({"entryId":id}))
                            .await?;
                    }
                }
            }
            _ => return Err(CdpError::Said("Unknown browser navigation action.".into())),
        }
        Ok(())
    }
}

impl crate::Engine {
    pub fn browser_installing(&self) -> Option<super::download::Progress> {
        self.inner.browser.installing()
    }
    pub fn browser_viewport(&self) -> Option<(u32, u32)> {
        self.inner.config.read().browser.viewport()
    }
    /// Which browser serves the shared tabs: cached, never CDP or disk on the calling thread.
    pub fn browser_serving(&self) -> super::Serving {
        self.inner.browser.serving()
    }
    pub fn browser_state(&self, owner: &str, page: Option<u32>, serial: u64) -> Vec<WireTab> {
        use base64::Engine as _;
        // Allocated once per wire request: only open tabs, with at most one new frame encoded.
        self.browser_tabs(owner)
            .into_iter()
            .map(|tab| WireTab {
                number: tab.number,
                title: tab.title,
                url: tab.url,
                loading: tab.loading,
                controlled: tab.controlled,
                recording: tab.recording,
                zoom: tab.zoom,
                appearance: tab.appearance,
                serial: tab.picture.serial,
                width: tab.picture.width,
                height: tab.picture.height,
                // The wire owns encoded bytes; shared JPEG bytes cannot be JSON strings by borrow.
                jpeg: (page == Some(tab.number) && serial != tab.picture.serial)
                    .then(|| {
                        tab.picture.jpeg.as_ref().map(|jpeg| {
                            base64::engine::general_purpose::STANDARD.encode(jpeg.as_slice())
                        })
                    })
                    .flatten(),
            })
            .collect()
    }

    /// The host's synchronous command boundary waits on its worker thread, never the UI.
    pub fn browser_action(&self, owner: &str, command: Command) -> Result<(), String> {
        // Owned: failure words cross the host protocol, its error type does not.
        futures::executor::block_on(self.browser_command(owner, command))
            .map_err(|why| why.to_string())
    }
    /// Cached state only, never CDP or disk on the calling thread.
    pub fn browser_tabs(&self, owner: &str) -> Vec<TabView> {
        self.inner.browser_tabs.snapshot(owner)
    }

    /// All CDP work runs on the engine's runtime; the UI awaits only its result.
    pub fn browser_command(
        &self,
        owner: &str,
        command: Command,
    ) -> impl Future<Output = Result<(), CdpError>> + use<> {
        // Shared across threads: the runtime owns the work after the UI callback returns.
        let inner = Arc::clone(&self.inner);
        // Owned: the command outlives the borrowed conversation identifier.
        let owner = owner.to_owned();
        let (send, receive) = futures::channel::oneshot::channel();
        self.inner.rt.spawn(async move {
            if inner.leaving() {
                let _ = send.send(Err(CdpError::Gone("the engine stopped".into())));
                return;
            }
            if let Command::Use { user } = command {
                // Kept for the next runs: set aside, the user's browser is not asked again.
                inner.set_config(|c| c.browser.set_bool("user_browser", user, true));
            }
            if matches!(
                command,
                Command::Open { .. }
                    | Command::Navigate { .. }
                    | Command::Record { active: true, .. }
                    | Command::Use { .. }
            ) {
                // Navigation uses the current search choice too; keystrokes copy no TOML.
                *inner.browser.preferences.write() = inner.config.read().browser.clone();
            }
            let result = match command {
                Command::Annotate {
                    page,
                    x,
                    y,
                    width,
                    height,
                    note,
                } => {
                    inner
                        .browser_annotate(&owner, page, [x, y, width, height], note)
                        .await
                }
                command => {
                    inner
                        .browser
                        .command(&inner.browser_tabs, &owner, command)
                        .await
                }
            };
            inner.browser_recorded();
            let _ = send.send(result);
        });
        async move {
            receive
                .await
                .map_err(|_| CdpError::Gone("the engine stopped".into()))?
        }
    }
}

impl crate::Inner {
    pub(crate) async fn browser_answer(
        &self,
        owner: &str,
        name: &str,
        input: &Value,
    ) -> alpaa_core::Say {
        if !self.config.read().browser.agents() {
            return alpaa_core::Say::text(
                "The user has turned off agent access to the shared browser in Settings. The browser remains available to the user.",
            );
        }
        if name == super::tools::OPEN {
            // Owned only on a new tab; read/click tools need no configuration copy.
            *self.browser.preferences.write() = self.config.read().browser.clone();
        }
        let answer = self
            .browser
            .answer(&self.browser_tabs, owner, name, input)
            .await;
        self.browser_recorded();
        answer
    }
}
