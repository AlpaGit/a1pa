//! The browser built in, shared by the user and the agents (item 53 of the list, its first part:
//! the engine's side). A Chromium of the machine, driven without a window through its DevTools
//! protocol (`cdp`): pages opened, read, clicked, typed into, captured. Nothing runs while no
//! page is open: the browser starts with the first and ends with the last (AGENTS.md §8).

// TEMP: the rest of item 53: the window's panel and its screencast, taking control, the floating
// preview, the port scanner, profiles, links, the search engine, annotations and recording, the
// terminal and the phone, the settings (the agents' access among them), Codex's own browser tools
// turned off in favour of these, the Chrome downloaded when the machine has none (waits for: the
// next agents of the list, plan in the Journal of the forty-fifth agent).

pub mod answer;
pub mod cdp;
pub mod find;
pub mod launch;
pub mod tools;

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
    _process: Option<launch::Running>,
    /// Shared with each call under way: one page's call never waits on another's answer.
    cdp: Arc<Cdp>,
    pages: Vec<Page>,
}

/// The browser built in: started on the first page, ended with the last.
pub struct Browser {
    /// Where its profile lives (cookies, storage): a1pa's own, under the data folder.
    profile: PathBuf,
    state: Mutex<Option<Open>>,
}

impl Browser {
    pub fn new(data: &Path) -> Browser {
        Browser {
            profile: data.join("browser").join("profile"),
            state: Mutex::new(None),
        }
    }

    /// Tests: drives the endpoint at `port` and `path` as a browser a1pa started.
    #[cfg(test)]
    async fn attach(&self, port: u16, path: &str) -> Result<(), CdpError> {
        let cdp = Cdp::connect(port, path).await?;
        *self.state.lock().await = Some(Open {
            _process: None,
            cdp: Arc::new(cdp),
            pages: Vec::new(),
        });
        Ok(())
    }

    /// Whether a browser runs now (a page is open).
    pub async fn running(&self) -> bool {
        self.state.lock().await.is_some()
    }

    /// Opens `url` in a new page, the browser started first if none runs.
    pub async fn open(&self, url: &str) -> Result<Page, CdpError> {
        let mut open = self.state.lock().await;
        if open.is_none() {
            let exe = find::installed()
                .ok_or_else(|| CdpError::Gone("no browser on this machine".into()))?;
            let process = launch::launch(&exe, &self.profile).await?;
            let cdp = Cdp::connect(process.port, &process.path).await?;
            *open = Some(Open {
                _process: Some(process),
                cdp: Arc::new(cdp),
                pages: Vec::new(),
            });
        }
        // INVARIANT: set just above when it was not.
        let o = open.as_mut().expect("the browser is open");
        let page = new_page(&o.cdp, url).await?;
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
            .cdp
            .call(
                None,
                "Target.closeTarget",
                json!({ "targetId": page.target }),
            )
            .await;
        o.pages.retain(|p| p != page);
        if o.pages.is_empty() {
            *open = None;
        }
        closed.map(drop)
    }

    /// The connection to the browser while it runs: held only to take it, never while a call
    /// waits for its answer (a page that loads would hold every other page's calls).
    async fn cdp(&self) -> Result<Arc<Cdp>, CdpError> {
        let open = self.state.lock().await;
        let o = open
            .as_ref()
            .ok_or_else(|| CdpError::Gone("no page is open".into()))?;
        // Shared: the call holds the connection, the state lets it go.
        Ok(Arc::clone(&o.cdp))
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
