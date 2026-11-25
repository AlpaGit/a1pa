//! The browser's tools answered (`tools`), for the agents of the conversations: the pages each
//! one opened, by number, what each page's console said and the requests it made (heard as they
//! come, the last `KEPT` of each), and its elements as `browser_read` last numbered them. A page
//! is its conversation's: another's number is no page here.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use alpaa_core::{Img, Say};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::tools::{ACT, OPEN, READ};
use super::{Browser, CdpError, Page};

/// The console's lines and the requests kept per page: the latest.
const KEPT: usize = 50;
/// The characters of a page's text an answer gives at most: its start.
const TEXT_MOST: usize = 8_000;
/// The start of a page's text `browser_open` gives.
const OPENED_TEXT: usize = 1_500;
/// How long an opened page is waited for before its text is read, and how often it is looked
/// at meanwhile.
const LOAD: Duration = Duration::from_secs(5);
const LOAD_EVERY: Duration = Duration::from_millis(100);

/// What a page said: its console's lines (errors too) and its requests.
#[derive(Default)]
pub(super) struct Heard {
    pub(super) console: VecDeque<String>,
    pub(super) requests: VecDeque<String>,
}

impl Heard {
    pub(super) fn keep(list: &mut VecDeque<String>, line: String) {
        if list.len() == KEPT {
            list.pop_front();
        }
        list.push_back(line);
    }
}

/// A page an agent opened.
pub(super) struct Tab {
    pub(super) n: u32,
    /// The conversation whose agent opened it.
    pub(super) owner: String,
    pub(super) page: Page,
    /// Identifies the process generation without keeping an obsolete connection alive.
    connection: std::sync::Weak<super::Cdp>,
    /// Shared with the event reader: the UI sees only the latest image and page state.
    pub(super) presentation: Arc<Mutex<super::interface::Presentation>>,
    pub(super) controlled: std::sync::atomic::AtomicBool,
    pub(super) released: tokio::sync::Notify,
    /// Shared with the task that listens to the page.
    heard: Arc<Mutex<Heard>>,
    /// The centers of the elements `browser_read` numbered last (from 1), in the page's pixels:
    /// behind the page's own lock, held for a whole read or act on it, so one page's slow load
    /// never holds another's.
    pub(super) elements: tokio::sync::Mutex<Vec<(f64, f64)>>,
    listen: tokio::task::JoinHandle<()>,
    /// Separately scheduled: a slow title query must not postpone viewer lease expiry.
    watch: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.listen.abort();
        if let Some(watch) = self.watch.get_mut().take() {
            watch.abort();
        }
    }
}

/// The pages the agents opened. The list's lock is held only to find, add or take away a page.
#[derive(Default)]
pub struct Tabs {
    /// Shared with the call working on a page, which holds it past the list's lock.
    pub(super) open: Mutex<Vec<Arc<Tab>>>,
    next: AtomicU32,
}

impl Tabs {
    pub(super) fn prune(open: &mut Vec<Arc<Tab>>) {
        open.retain(|tab| {
            let alive = !tab.presentation.lock().closed
                && tab.connection.upgrade().is_some_and(|cdp| cdp.is_alive());
            if !alive {
                // An agent waiting for a vanished user's tab must wake and observe Gone.
                tab.controlled.store(false, Ordering::Release);
                tab.released.notify_waiters();
                tab.presentation.lock().picture = super::interface::Picture::default();
            }
            alive
        });
    }

    /// Page `n`, when conversation `owner`'s agent opened it.
    pub(super) fn of(&self, owner: &str, n: u32) -> Option<Arc<Tab>> {
        let mut open = self.open.lock();
        Self::prune(&mut open);
        open.iter()
            .find(|t| t.n == n && t.owner == owner)
            .map(Arc::clone)
    }
}

impl Browser {
    /// One of the browser's tools, called by conversation `owner`'s agent: its answer.
    pub async fn answer(&self, tabs: &Tabs, owner: &str, name: &str, input: &Value) -> Say {
        let page = input.get("page").and_then(Value::as_u64).map(|n| n as u32);
        let went = match name {
            OPEN => {
                let url = input.get("url").and_then(Value::as_str).unwrap_or("");
                self.open_for(tabs, owner, url, page).await
            }
            READ => {
                let what = input.get("what").and_then(Value::as_str).unwrap_or("");
                self.read_for(tabs, owner, page, what).await
            }
            ACT => self.act_for(tabs, owner, page, input).await,
            // Allocated: the answer, once.
            _ => Ok(Say::text(format!("No tool {name}."))),
        };
        // Allocated: the browser's words, once.
        went.unwrap_or_else(|e| Say::text(format!("The browser said: {e}")))
    }

    pub(super) async fn open_for(
        &self,
        tabs: &Tabs,
        owner: &str,
        url: &str,
        page: Option<u32>,
    ) -> Result<Say, CdpError> {
        self.open_for_in(tabs, owner, url, page, super::Join::Any)
            .await
    }

    /// As `open_for`, a new page opening only where `join` allows.
    pub(super) async fn open_for_in(
        &self,
        tabs: &Tabs,
        owner: &str,
        url: &str,
        page: Option<u32>,
        join: super::Join,
    ) -> Result<Say, CdpError> {
        if url.is_empty() {
            return Ok(Say::text("browser_open takes an address."));
        }
        let tab = match page {
            Some(n) => {
                let Some(tab) = tabs.of(owner, n) else {
                    return Ok(no_page(n));
                };
                let mut elements = tab.agent_access().await;
                self.navigate(&tab.page, url).await?;
                elements.clear();
                drop(elements);
                tab
            }
            None => {
                // A blank page first, listened to before it goes anywhere: its console and its
                // requests are heard from their first line on.
                let page = self.open_in("about:blank", join).await?;
                // Shared with the task that listens to it.
                let heard = Arc::default();
                // Shared with the CDP reader and snapshots across runtime and window threads.
                let presentation = Arc::default();
                let listen = match self
                    .listen(&page, Arc::clone(&heard), Arc::clone(&presentation))
                    .await
                {
                    Ok(listen) => listen,
                    Err(e) => {
                        // Never left open with no one to close it.
                        let _ = self.close(&page).await;
                        return Err(e);
                    }
                };
                let _ = self.on(&page, "Network.enable", json!({})).await;
                // One connection handle is shared with the expiry task; the tab itself keeps
                // only its weak generation identity, so it cannot prolong a lost browser.
                let connection = self.cdp().await?;
                let n = tabs.next.fetch_add(1, Ordering::Relaxed) + 1;
                // Shared: the list keeps it, this call works on it.
                let tab = Arc::new(Tab {
                    n,
                    // Owned: the tab keeps its conversation's id.
                    owner: owner.to_string(),
                    page,
                    connection: Arc::downgrade(&connection),
                    presentation,
                    controlled: std::sync::atomic::AtomicBool::new(false),
                    released: tokio::sync::Notify::new(),
                    heard,
                    elements: tokio::sync::Mutex::default(),
                    listen,
                    watch: Mutex::new(None),
                });
                *tab.watch.lock() = Some(super::viewers::watch(&tab, connection));
                // Publish the tab while retaining its action lock until defaults and the
                // first navigation are applied; another interface cannot race its first zoom.
                let initializing = tab.elements.lock().await;
                tabs.open.lock().push(Arc::clone(&tab));
                // The compact preferences snapshot outlives the configuration lock during CDP.
                let preferences = self.preferences.read().clone();
                if let Some((width, height)) = preferences.viewport() {
                    self.on(
                        &tab.page,
                        "Emulation.setDeviceMetricsOverride",
                        json!({"width":width,"height":height,"deviceScaleFactor":1,"mobile":false}),
                    )
                    .await?;
                }
                self.set_tab_zoom(&tab, preferences.zoom()).await?;
                // Preferences returns only the three supported appearance values.
                if let Some(appearance) =
                    super::interface::appearance_number(preferences.appearance())
                {
                    self.set_tab_appearance(&tab, appearance).await?;
                }
                self.navigate(&tab.page, url).await?;
                drop(initializing);
                tab
            }
        };
        let n = tab.n;
        let _working = tab.agent_access().await;
        self.loaded(&tab.page).await;
        let title = self.eval(&tab.page, "document.title").await?;
        {
            let mut shown = tab.presentation.lock();
            // Reuse metadata buffers; even a terminal without a viewer needs a title and URL.
            shown.title.clear();
            shown.title.push_str(title.as_str().unwrap_or(""));
            shown.url.clear();
            shown.url.push_str(url);
        }
        let text = self.text(&tab.page).await?;
        // Allocated: the answer, once.
        Ok(Say::text(format!(
            "Page {n}: {}\n{}",
            title.as_str().unwrap_or_default(),
            cut(&text, OPENED_TEXT)
        )))
    }

    async fn read_for(
        &self,
        tabs: &Tabs,
        owner: &str,
        page: Option<u32>,
        what: &str,
    ) -> Result<Say, CdpError> {
        let n = page.unwrap_or(0);
        let Some(tab) = tabs.of(owner, n) else {
            return Ok(no_page(n));
        };
        let mut elements = tab.agent_access().await;
        let said = match what {
            "text" => cut(&self.text(&tab.page).await?, TEXT_MOST),
            "elements" => {
                let found = self.eval(&tab.page, ELEMENTS).await?;
                elements.clear();
                // Allocated: the list, once a read.
                let mut lines = Vec::new();
                for (k, e) in found.as_array().into_iter().flatten().enumerate() {
                    let (Some(kind), Some(label), Some(x), Some(y)) = (
                        e.get(0).and_then(Value::as_str),
                        e.get(1).and_then(Value::as_str),
                        e.get(2).and_then(Value::as_f64),
                        e.get(3).and_then(Value::as_f64),
                    ) else {
                        continue;
                    };
                    elements.push((x, y));
                    // Allocated: one line an element.
                    lines.push(format!("{} {kind} {label}", k + 1));
                }
                let mut shown = match lines.is_empty() {
                    true => "No element to act on in sight.".into(),
                    false => lines.join("\n"),
                };
                if let Ok(tree) = self
                    .on(&tab.page, "Accessibility.getFullAXTree", json!({}))
                    .await
                {
                    shown.push_str("\n\nAccessibility tree:\n");
                    for node in tree
                        .get("nodes")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if node.get("ignored").and_then(Value::as_bool) == Some(true) {
                            continue;
                        }
                        let role = node
                            .pointer("/role/value")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let name = node
                            .pointer("/name/value")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if !role.is_empty() {
                            shown.push_str(role);
                            if !name.is_empty() {
                                shown.push(' ');
                                shown.push_str(name);
                            }
                            shown.push('\n');
                        }
                    }
                }
                cut(&shown, TEXT_MOST)
            }
            "capture" => {
                let png = self.capture(&tab.page).await?;
                return Ok(Say {
                    // Allocated: the answer and its image's type, once.
                    text: format!("Page {n}, as it shows now."),
                    imgs: vec![Img {
                        mime: "image/png".into(),
                        data: png.into(),
                    }],
                });
            }
            "console" | "requests" => {
                let heard = tab.heard.lock();
                let list = match what {
                    "console" => &heard.console,
                    _ => &heard.requests,
                };
                match list.is_empty() {
                    // Allocated: the answer, once.
                    true => format!("Nothing in the {what} of page {n} yet."),
                    // Allocated: the lines, once a read.
                    false => list.iter().cloned().collect::<Vec<_>>().join("\n"),
                }
            }
            _ => "browser_read reads text, elements, capture, console or requests.".into(),
        };
        Ok(Say::text(said))
    }

    async fn act_for(
        &self,
        tabs: &Tabs,
        owner: &str,
        page: Option<u32>,
        input: &Value,
    ) -> Result<Say, CdpError> {
        let n = page.unwrap_or(0);
        let Some(tab) = tabs.of(owner, n) else {
            return Ok(no_page(n));
        };
        let mut elements = tab.agent_access().await;
        let action = input.get("action").and_then(Value::as_str).unwrap_or("");
        let text = input.get("text").and_then(Value::as_str).unwrap_or("");
        let element = input
            .get("element")
            .and_then(Value::as_u64)
            .and_then(|k| (k as usize).checked_sub(1))
            .and_then(|k| elements.get(k).copied());
        let needs_element = matches!(action, "click" | "type");
        if needs_element && element.is_none() {
            return Ok(Say::text(
                "No such element: read the page's elements first (browser_read).",
            ));
        }
        match action {
            "click" | "type" => {
                if let Some((x, y)) = element {
                    self.click(&tab.page, x, y).await?;
                }
                if action == "type" {
                    self.type_text(&tab.page, text).await?;
                    if input.get("submit").and_then(Value::as_bool) == Some(true) {
                        self.key(&tab.page, "Enter").await?;
                    }
                }
            }
            "key" => self.key(&tab.page, text).await?,
            "scroll" => {
                let dy = input.get("dy").and_then(Value::as_i64).unwrap_or(400);
                let wheel =
                    json!({ "type": "mouseWheel", "x": 100, "y": 100, "deltaX": 0, "deltaY": dy });
                self.on(&tab.page, "Input.dispatchMouseEvent", wheel)
                    .await?;
            }
            "back" | "forward" => {
                let history = self
                    .on(&tab.page, "Page.getNavigationHistory", json!({}))
                    .await?;
                let at = history
                    .get("currentIndex")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let to = if action == "back" { at - 1 } else { at + 1 };
                let entry = history
                    .get("entries")
                    .and_then(Value::as_array)
                    .and_then(|e| e.get(usize::try_from(to).ok()?))
                    .and_then(|e| e.get("id"))
                    .cloned();
                let Some(id) = entry else {
                    // Allocated: the answer, once.
                    return Ok(Say::text(format!(
                        "Page {n} has nothing to go {action} to."
                    )));
                };
                self.on(
                    &tab.page,
                    "Page.navigateToHistoryEntry",
                    json!({ "entryId": id }),
                )
                .await?;
            }
            "reload" => {
                self.on(&tab.page, "Page.reload", json!({})).await?;
            }
            "close" => {
                self.finish_recording(&tab).await?;
                tabs.open.lock().retain(|t| !Arc::ptr_eq(t, &tab));
                self.close(&tab.page).await?;
                // Allocated: the answer, once.
                return Ok(Say::text(format!("Page {n} closed.")));
            }
            _ => {
                return Ok(Say::text(
                    "browser_act does click, type, key, scroll, back, forward, reload or close.",
                ));
            }
        }
        // What was numbered may have moved, or gone: read the elements again before the next act.
        elements.clear();
        // Allocated: the answer, once.
        Ok(Say::text(format!("Done: {action} on page {n}.")))
    }

    /// The value of `expression` in `page`.
    pub(super) async fn eval(&self, page: &Page, expression: &str) -> Result<Value, CdpError> {
        let v = self
            .on(
                page,
                "Runtime.evaluate",
                json!({ "expression": expression, "returnByValue": true }),
            )
            .await?;
        Ok(v.pointer("/result/value").cloned().unwrap_or(Value::Null))
    }

    /// Waits for `page` to have loaded, `LOAD` at most.
    async fn loaded(&self, page: &Page) {
        let start = tokio::time::Instant::now();
        while start.elapsed() < LOAD {
            let done = self.eval(page, "document.readyState").await;
            if done.is_err() || done.as_ref().is_ok_and(|v| v == "complete") {
                return;
            }
            tokio::time::sleep(LOAD_EVERY).await;
        }
    }

    /// `key` pressed and let go in `page` (a key's name: Enter, Escape, Tab, ArrowDown...).
    pub(super) async fn key(&self, page: &Page, key: &str) -> Result<(), CdpError> {
        let mut modifiers = 0_u8;
        let mut key = key;
        while let Some((modifier, rest)) = key.split_once('+') {
            modifiers |= match modifier {
                "Alt" => 1,
                "Ctrl" => 2,
                "Meta" => 4,
                "Shift" => 8,
                _ => return Err(CdpError::Said("unknown key modifier".into())),
            };
            key = rest;
        }
        let (code, text) = match key {
            "Enter" => (13, "\r"),
            "Tab" => (9, ""),
            "Escape" => (27, ""),
            "Backspace" => (8, ""),
            "Delete" => (46, ""),
            "Space" | " " => (32, " "),
            "ArrowLeft" => (37, ""),
            "ArrowUp" => (38, ""),
            "ArrowRight" => (39, ""),
            "ArrowDown" => (40, ""),
            "PageUp" => (33, ""),
            "PageDown" => (34, ""),
            "Home" => (36, ""),
            "End" => (35, ""),
            // Allocated: the refusal's words, once.
            _ => return Err(CdpError::Said(format!("no key named {key}"))),
        };
        for kind in ["keyDown", "keyUp"] {
            let mut event = json!({ "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "modifiers":modifiers });
            if kind == "keyDown" && !text.is_empty() {
                event["text"] = json!(text);
            }
            self.on(page, "Input.dispatchKeyEvent", event).await?;
        }
        Ok(())
    }
}

/// The start of `text`, `most` characters at most, its cut said.
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        // Allocated: the answer's text, once.
        Some((at, _)) => format!("{}\n[the first {most} characters]", &text[..at]),
        None => text.to_string(),
    }
}

fn no_page(n: u32) -> Say {
    // Allocated: the answer, once.
    Say::text(format!("No page {n} in this chat: browser_open opens one."))
}

/// The elements one acts on, in sight: a role (or tag), a label, and the center of the part of it
/// the page shows (one out of the view is no element to click: the agent scrolls to it first).
const ELEMENTS: &str = r#"(() => {
  const out = [];
  const w = window.innerWidth, h = window.innerHeight;
  const sel = 'a[href],button,input,textarea,select,summary,[role=button],[role=link],[role=checkbox],[role=tab],[role=menuitem],[contenteditable=""],[contenteditable=true],[onclick]';
  for (const e of document.querySelectorAll(sel)) {
    const r = e.getBoundingClientRect();
    const left = Math.max(r.left, 0), right = Math.min(r.right, w);
    const top = Math.max(r.top, 0), bottom = Math.min(r.bottom, h);
    if (right - left < 1 || bottom - top < 1) continue;
    if (getComputedStyle(e).visibility === 'hidden') continue;
    const label = (e.getAttribute('aria-label') || e.innerText || e.value || e.placeholder || e.title || e.name || '').trim().replace(/\s+/g, ' ').slice(0, 80);
    out.push([e.getAttribute('role') || e.tagName.toLowerCase(), label, (left + right) / 2, (top + bottom) / 2]);
    if (out.length >= 150) break;
  }
  return out;
})()"#;
