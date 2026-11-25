//! The browser built in, shared by the user and the agents, driven through its DevTools
//! protocol (`cdp`): pages opened, read, clicked, typed into, captured. The user's own browser
//! when they opened its remote debugging and let a1pa in (`user`), joined once and held while
//! a1pa runs; else a Chromium of the machine or its private fallback, without a window, which
//! runs only while a page is open: it starts with the first and ends with the last (AGENTS.md
//! §8).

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
pub mod user;
mod viewers;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{Value, json};
use tokio::sync::Mutex;

pub use cdp::{Cdp, CdpError, CdpEvent};
pub use user::{Installed, Serving};

/// A page open in the browser: its target, the session that drives it, and the connection it
/// was opened on, the only one it acts through. A target outlives a connection to the user's
/// browser: on a later one, the tab a1pa let go of is the user's.
// Cloned: the caller names the page by it too, while the browser keeps its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub target: String,
    pub session: String,
    connection: u64,
}

/// Where a new page may open: wherever the browser serves, or only in a1pa's own (an import
/// of cookies, which never writes into the user's browser).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    Any,
    OwnOnly,
}

/// The browser while it serves: the process (None when a1pa did not start it: the user's
/// browser, a test's endpoint), the connection, and the pages that keep a1pa's own running.
struct Open {
    live: Arc<Live>,
    pages: Vec<Page>,
}

impl Open {
    /// Whether a1pa's own browser has nothing left to serve: no page, no import. The user's
    /// is held while a1pa runs, since it asks the user again for each new connection.
    fn ended(&self) -> bool {
        self.live.user.is_none()
            && self.pages.is_empty()
            && self.live.leases.load(std::sync::atomic::Ordering::Acquire) == 0
    }
}

/// An import lease keeps the process alive when the last page is closed concurrently.
struct Live {
    process: Option<Mutex<launch::Running>>,
    cdp: Arc<Cdp>,
    leases: std::sync::atomic::AtomicUsize,
    /// Told when an import lets go of it, for a switch waiting on its last cookie.
    released: tokio::sync::Notify,
    /// The user's own browser it is (None: a1pa's): never closed, only let go of.
    user: Option<Installed>,
    /// Which connection of this run it is, as its pages name it.
    generation: u64,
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
        self.live.released.notify_waiters();
        // Async cleanup never holds the state lock during import IO. Ownership, rather than a
        // timer or GC, makes the last import release an otherwise empty browser.
        let state = Arc::clone(&self.state);
        let live = Arc::clone(&self.live);
        tokio::spawn(async move {
            let mut state = state.lock().await;
            if state
                .as_ref()
                .is_some_and(|open| Arc::ptr_eq(&open.live, &live) && open.ended())
            {
                live.finish().await;
                *state = None;
            }
        });
    }
}

impl Live {
    async fn finish(&self) {
        if self.user.is_some() {
            // The user's browser and every tab in it stay as they are: a1pa only lets go.
            self.cdp.close();
            return;
        }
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

/// The browser built in: started or joined on the first page; a1pa's own ends with the last.
pub struct Browser {
    /// Where its profile lives (cookies, storage): a1pa's own, under the data folder.
    profile: PathBuf,
    /// The user's installed browsers a1pa may join; none for a throwaway run (a test, a
    /// capture), which never reaches the user's own.
    user: Vec<user::Root>,
    /// Which browser serves, for the interfaces: read without the state's lock.
    serving: parking_lot::Mutex<Serving>,
    /// The endpoint of the user's browser that refused to let a1pa in: not asked again until it
    /// changes (the browser restarted) or the user asks.
    declined: parking_lot::Mutex<Option<(u16, String)>>,
    /// Counts the user's choices of a1pa's own browser: a wait for the user's leave that sees
    /// it move ends, whenever the choice came.
    set_aside: tokio::sync::watch::Sender<u64>,
    /// The next connection's number (`Live::generation`).
    generations: std::sync::atomic::AtomicU64,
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
        // The user's browser is let go of with its closing frame, not cut by the process's end.
        self.state.try_lock().map_or(true, |state| {
            state
                .as_ref()
                .is_some_and(|open| open.live.process.is_some() || open.live.user.is_some())
        })
    }

    /// A number for a new connection (`Live::generation`).
    fn generation(&self) -> u64 {
        self.generations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// Transient download state only: no disk, process or network access on the UI thread.
    pub fn installing(&self) -> Option<download::Progress> {
        self.install.progress()
    }

    /// `user`: the user's installed browsers it may join (`user::roots`), none for a throwaway
    /// run.
    pub fn new(data: &Path, user: Vec<user::Root>) -> Browser {
        Browser {
            profile: data.join("browser").join("profile"),
            user,
            serving: parking_lot::Mutex::default(),
            declined: parking_lot::Mutex::default(),
            set_aside: tokio::sync::watch::channel(0).0,
            generations: std::sync::atomic::AtomicU64::new(0),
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
                released: tokio::sync::Notify::new(),
                user: None,
                generation: self.generation(),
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

    /// Opens `url` in a new page, the browser joined or started first if none serves.
    pub async fn open(&self, url: &str) -> Result<Page, CdpError> {
        self.open_in(url, Join::Any).await
    }

    async fn open_in(&self, url: &str, join: Join) -> Result<Page, CdpError> {
        let mut open = self.state.lock().await;
        discard_dead(&mut open);
        if join == Join::OwnOnly && open.as_ref().is_some_and(|o| o.live.user.is_some()) {
            return Err(CdpError::Said("the user's own browser serves".into()));
        }
        if open.is_none() {
            let live = match self.join_user(join).await {
                Some(live) => live,
                None => self.start().await?,
            };
            *open = Some(Open {
                live,
                pages: Vec::new(),
            });
        }
        // INVARIANT: set just above when it was not.
        let o = open.as_mut().expect("the browser is open");
        // Never replay createTarget after a lost answer: its effect is uncertain. A later new
        // request discards a dead connection before launching a replacement.
        let page = new_page(&o.live, url).await?;
        if o.live.user.is_none() {
            // Cloned: the caller names the page by it too.
            o.pages.push(page.clone());
        }
        Ok(page)
    }

    /// a1pa's own browser, started now.
    async fn start(&self) -> Result<Arc<Live>, CdpError> {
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
        // Shared across runtime tasks only while a profile import is in flight; the connection
        // is shared with each tab's listener.
        Ok(Arc::new(Live {
            process: Some(Mutex::new(process)),
            cdp: Arc::new(cdp),
            leases: std::sync::atomic::AtomicUsize::new(0),
            released: tokio::sync::Notify::new(),
            user: None,
            generation: self.generation(),
        }))
    }

    /// Closes `page`; the last one closed ends a1pa's own browser. A page of a connection let
    /// go of is no longer a1pa's: nothing is closed.
    pub async fn close(&self, page: &Page) -> Result<(), CdpError> {
        let mut open = self.state.lock().await;
        let Some(o) = open
            .as_mut()
            .filter(|o| o.live.generation == page.connection)
        else {
            return Ok(());
        };
        let closed = if o.live.user.is_some() {
            let_go(&o.live.cdp, page).await
        } else {
            o.live
                .cdp
                .call(
                    None,
                    "Target.closeTarget",
                    json!({ "targetId": page.target }),
                )
                .await
                .map(drop)
        };
        o.pages.retain(|p| p != page);
        if o.ended() {
            o.live.finish().await;
            *open = None;
        }
        closed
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

    /// The connection `page` was opened on, while it serves.
    async fn cdp_for(&self, page: &Page) -> Result<Arc<Cdp>, CdpError> {
        let mut open = self.state.lock().await;
        discard_dead(&mut open);
        let o = open
            .as_ref()
            .filter(|o| o.live.generation == page.connection)
            .ok_or_else(|| CdpError::Gone("the page's browser was let go of".into()))?;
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
        let cdp = self.cdp_for(page).await?;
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

/// A new page on `url`, attached on its own session (flattened on `live`'s connection). In the
/// user's browser, it opens behind their tab, their window left where it is, and is told it
/// shows so that it draws as a page of a1pa's own browser does.
async fn new_page(live: &Live, url: &str) -> Result<Page, CdpError> {
    let (cdp, behind) = (&live.cdp, live.user.is_some());
    let made = cdp
        .call(
            None,
            "Target.createTarget",
            if behind {
                json!({ "url": url, "background": true })
            } else {
                json!({ "url": url })
            },
        )
        .await?;
    let target = made
        .get("targetId")
        .and_then(Value::as_str)
        .ok_or_else(|| CdpError::Said("no target made".into()))?;
    match attach(cdp, target, behind).await {
        Ok(session) => Ok(Page {
            // Owned: the page outlives the browser's answers.
            target: target.to_string(),
            session,
            connection: live.generation,
        }),
        Err(why) => {
            // Made but not driven: never left behind, alone, in a browser.
            let _ = cdp
                .call(None, "Target.closeTarget", json!({ "targetId": target }))
                .await;
            Err(why)
        }
    }
}

/// The session that drives `target`, its page's events enabled.
async fn attach(cdp: &Cdp, target: &str, behind: bool) -> Result<String, CdpError> {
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
    if behind {
        // A tab behind another stops drawing and slows its timers: emulating focus keeps it
        // drawn and its frames streamed, without bringing anything to the front. Without it the
        // page still reads and captures; only its live picture waits for it to show.
        let shown = cdp
            .call(
                Some(session),
                "Emulation.setFocusEmulationEnabled",
                json!({ "enabled": true }),
            )
            .await;
        if let Err(why) = shown {
            tracing::debug!("a page behind the user's tab draws only once shown: {why}");
        }
    }
    // Owned: the page keeps its session.
    Ok(session.to_string())
}

/// a1pa's tab in the user's browser closed, unless it is the browser's last page: closing that
/// one would close the browser's window, and the browser with it. It is then left blank, to the
/// user, and let go of.
async fn let_go(cdp: &Cdp, page: &Page) -> Result<(), CdpError> {
    let targets = cdp.call(None, "Target.getTargets", json!({})).await?;
    let others = targets
        .get("targetInfos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|t| {
            t.get("type").and_then(Value::as_str) == Some("page")
                && t.get("targetId").and_then(Value::as_str) != Some(&page.target)
        });
    if others {
        return cdp
            .call(
                None,
                "Target.closeTarget",
                json!({ "targetId": page.target }),
            )
            .await
            .map(drop);
    }
    cdp.call(
        Some(&page.session),
        "Page.navigate",
        json!({ "url": "about:blank" }),
    )
    .await?;
    cdp.call(
        None,
        "Target.detachFromTarget",
        json!({ "sessionId": page.session }),
    )
    .await
    .map(drop)
}

#[cfg(test)]
mod tests;
