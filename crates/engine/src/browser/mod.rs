//! The browser built in, shared by the user and the agents. A Chromium of the machine or its
//! private fallback, driven without a window through its DevTools
//! protocol (`cdp`): pages opened, read, clicked, typed into, captured. Nothing runs while no
//! page is open: the browser starts with the first and ends with the last (AGENTS.md §8).

mod address;
mod annotations;
pub mod answer;
pub mod cdp;
pub mod download;
mod events;
pub mod find;
mod frames;
pub mod interface;
pub mod launch;
pub mod preferences;
mod presentation;
pub mod previews;
pub mod profiles;
mod recording;
pub mod said;
pub mod tools;
mod viewers;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{Value, json};
use tokio::sync::Mutex;

pub use cdp::{Cdp, CdpError, CdpEvent};

/// A page open in the browser: its target and the session that drives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub target: String,
    pub session: String,
}

/// The browser while pages are open: the process (None when a1pa did not start it: a test's
/// endpoint), the connection, the pages.
struct Open {
    live: Arc<Live>,
    pages: Vec<Page>,
}

/// An import lease keeps the process alive when the last page is closed concurrently.
struct Live {
    process: Option<Mutex<launch::Running>>,
    cdp: Arc<Cdp>,
    leases: std::sync::atomic::AtomicUsize,
}

struct Lease {
    live: Arc<Live>,
    state: Arc<Mutex<Option<Open>>>,
}

impl std::ops::Deref for Lease {
    type Target = Cdp;
    fn deref(&self) -> &Cdp {
        &self.live.cdp
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.live
            .leases
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        // Async cleanup never holds the state lock during import IO. Ownership, rather than a
        // timer or GC, makes the last import release an otherwise empty browser.
        let state = Arc::clone(&self.state);
        let live = Arc::clone(&self.live);
        tokio::spawn(async move {
            let mut state = state.lock().await;
            if state.as_ref().is_some_and(|open| {
                open.pages.is_empty()
                    && Arc::ptr_eq(&open.live, &live)
                    && live.leases.load(std::sync::atomic::Ordering::Acquire) == 0
            }) {
                live.finish().await;
                *state = None;
            }
        });
    }
}

impl Live {
    async fn finish(&self) {
        // Chromium must flush cookies and profile data before process ownership is released.
        // A broken peer cannot delay shutdown indefinitely; Drop remains the kill fallback.
        if self.cdp.is_alive() {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                self.cdp.call(None, "Browser.close", json!({})),
            )
            .await;
        }
        if let Some(process) = &self.process {
            process.lock().await.finish().await;
        }
    }
}

/// The browser built in: started on the first page, ended with the last.
pub struct Browser {
    /// Where its profile lives (cookies, storage): a1pa's own, under the data folder.
    profile: PathBuf,
    state: Arc<Mutex<Option<Open>>>,
    preferences: parking_lot::RwLock<preferences::Preferences>,
    previews: previews::Previews,
    recordings: recording::Recordings,
    install: download::Installer,
}

impl Browser {
    pub(super) fn needs_shutdown(&self) -> bool {
        // Never wait on an async lock from a synchronous quit. An idle engine (including a
        // fixture with no owned child) has nothing to flush; a pending launch is conservatively
        // handled by the runtime worker after it acquires the lock.
        self.state.try_lock().map_or(true, |state| {
            state
                .as_ref()
                .is_some_and(|open| open.live.process.is_some())
        })
    }

    /// Transient download state only: no disk, process or network access on the UI thread.
    pub fn installing(&self) -> Option<download::Progress> {
        self.install.progress()
    }

    pub fn new(data: &Path) -> Browser {
        Browser {
            profile: data.join("browser").join("profile"),
            // Shared only with asynchronous lease cleanup after the requesting future ends.
            state: Arc::new(Mutex::new(None)),
            preferences: parking_lot::RwLock::default(),
            previews: previews::Previews::default(),
            recordings: recording::Recordings::new(data),
            install: download::Installer::default(),
        }
    }

    /// Tests: drives the endpoint at `port` and `path` as a browser a1pa started.
    #[cfg(test)]
    async fn attach(&self, port: u16, path: &str) -> Result<(), CdpError> {
        let cdp = Cdp::connect(port, path).await?;
        *self.state.lock().await = Some(Open {
            live: Arc::new(Live {
                process: None,
                cdp: Arc::new(cdp),
                leases: std::sync::atomic::AtomicUsize::new(0),
            }),
            pages: Vec::new(),
        });
        Ok(())
    }

    /// Whether a browser runs now (a page is open).
    pub async fn running(&self) -> bool {
        let mut open = self.state.lock().await;
        discard_dead(&mut open);
        open.is_some()
    }

    /// Opens `url` in a new page, the browser started first if none runs.
    pub async fn open(&self, url: &str) -> Result<Page, CdpError> {
        let mut open = self.state.lock().await;
        discard_dead(&mut open);
        if open.is_none() {
            let exe = match find::installed() {
                Some(exe) => exe,
                None => {
                    self.install
                        .executable(self.profile.parent().expect("profile parent"))
                        .await?
                }
            };
            let process = launch::launch(&exe, &self.profile).await?;
            let cdp = Cdp::connect(process.port, &process.path).await?;
            *open = Some(Open {
                // Shared across runtime tasks only while a profile import is in flight.
                live: Arc::new(Live {
                    process: Some(Mutex::new(process)),
                    cdp: Arc::new(cdp),
                    leases: std::sync::atomic::AtomicUsize::new(0),
                }),
                pages: Vec::new(),
            });
        }
        // INVARIANT: set just above when it was not.
        let o = open.as_mut().expect("the browser is open");
        // Never replay createTarget after a lost answer: its effect is uncertain. A later new
        // request discards a dead connection before launching a replacement.
        let page = new_page(&o.live.cdp, url).await?;
        // Cloned: the caller names the page by it too.
        o.pages.push(page.clone());
        Ok(page)
    }

    /// Closes `page`; the last one closed ends the browser.
    pub async fn close(&self, page: &Page) -> Result<(), CdpError> {
        let mut open = self.state.lock().await;
        let Some(o) = open.as_mut() else {
            return Ok(());
        };
        let closed = o
            .live
            .cdp
            .call(
                None,
                "Target.closeTarget",
                json!({ "targetId": page.target }),
            )
            .await;
        o.pages.retain(|p| p != page);
        if o.pages.is_empty() && o.live.leases.load(std::sync::atomic::Ordering::Acquire) == 0 {
            o.live.finish().await;
            *open = None;
        }
        closed.map(drop)
    }

    /// The connection to the browser while it runs: held only to take it, never while a call
    /// waits for its answer (a page that loads would hold every other page's calls).
    async fn cdp(&self) -> Result<Arc<Cdp>, CdpError> {
        let mut open = self.state.lock().await;
        discard_dead(&mut open);
        let o = open
            .as_ref()
            .ok_or_else(|| CdpError::Gone("no page is open".into()))?;
        // Shared: the call holds the connection, the state lets it go.
        Ok(Arc::clone(&o.live.cdp))
    }

    async fn lease(&self) -> Result<Lease, CdpError> {
        let mut state = self.state.lock().await;
        discard_dead(&mut state);
        let open = state
            .as_ref()
            .ok_or_else(|| CdpError::Gone("no page is open".into()))?;
        open.live
            .leases
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        // Only profile imports share process ownership; event listeners share the CDP alone.
        Ok(Lease {
            live: Arc::clone(&open.live),
            state: Arc::clone(&self.state),
        })
    }

    /// Flush the owned profile before normal engine shutdown or handover.
    pub async fn shutdown(&self) {
        let mut state = self.state.lock().await;
        if let Some(open) = state.as_ref() {
            open.live.finish().await;
        }
        *state = None;
    }

    /// Calls `method` on `page`, the browser running.
    async fn on(&self, page: &Page, method: &str, params: Value) -> Result<Value, CdpError> {
        let cdp = self.cdp().await?;
        cdp.call(Some(&page.session), method, params).await
    }

    /// Goes to `url` in `page`.
    pub async fn navigate(&self, page: &Page, url: &str) -> Result<(), CdpError> {
        self.on(page, "Page.navigate", json!({ "url": url }))
            .await
            .map(drop)
    }

    /// The text `page` shows.
    pub async fn text(&self, page: &Page) -> Result<String, CdpError> {
        let v = self
            .on(
                page,
                "Runtime.evaluate",
                json!({ "expression": "document.body ? document.body.innerText : ''", "returnByValue": true }),
            )
            .await?;
        Ok(v.pointer("/result/value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            // Owned: the answer outlives the browser's.
            .to_string())
    }

    /// A click of the left button at `(x, y)`, in the page's CSS pixels.
    pub async fn click(&self, page: &Page, x: f64, y: f64) -> Result<(), CdpError> {
        for kind in ["mousePressed", "mouseReleased"] {
            self.on(
                page,
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }),
            )
            .await?;
        }
        Ok(())
    }

    /// `text` typed where the page's focus is.
    pub async fn type_text(&self, page: &Page, text: &str) -> Result<(), CdpError> {
        self.on(page, "Input.insertText", json!({ "text": text }))
            .await
            .map(drop)
    }

    /// What `page` shows, as a PNG.
    pub async fn capture(&self, page: &Page) -> Result<Vec<u8>, CdpError> {
        let v = self
            .on(page, "Page.captureScreenshot", json!({ "format": "png" }))
            .await?;
        let data = v.get("data").and_then(Value::as_str).unwrap_or_default();
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| CdpError::Said(e.to_string()))
    }
}

fn discard_dead(open: &mut Option<Open>) {
    if open.as_ref().is_some_and(|open| !open.live.cdp.is_alive()) {
        tracing::warn!("restarting the shared browser after its CDP connection closed");
        *open = None;
    }
}

/// A new page on `url`, attached on its own session (flattened on the browser's connection).
async fn new_page(cdp: &Cdp, url: &str) -> Result<Page, CdpError> {
    let made = cdp
        .call(None, "Target.createTarget", json!({ "url": url }))
        .await?;
    let target = made
        .get("targetId")
        .and_then(Value::as_str)
        .ok_or_else(|| CdpError::Said("no target made".into()))?;
    let attached = cdp
        .call(
            None,
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
        )
        .await?;
    let session = attached
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or_else(|| CdpError::Said("no session".into()))?;
    for domain in ["Page.enable", "Runtime.enable"] {
        cdp.call(Some(session), domain, json!({})).await?;
    }
    Ok(Page {
        // Owned: the page outlives the browser's answers.
        target: target.to_string(),
        session: session.to_string(),
    })
}

#[cfg(test)]
mod tests;
