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
struct Heard {
    console: VecDeque<String>,
    requests: VecDeque<String>,
}

impl Heard {
    fn keep(list: &mut VecDeque<String>, line: String) {
        if list.len() == KEPT {
            list.pop_front();
        }
        list.push_back(line);
    }
}

/// A page an agent opened.
struct Tab {
    n: u32,
    /// The conversation whose agent opened it.
    owner: String,
    page: Page,
    /// Shared with the task that listens to the page.
    heard: Arc<Mutex<Heard>>,
    /// The centers of the elements `browser_read` numbered last (from 1), in the page's pixels:
    /// behind the page's own lock, held for a whole read or act on it, so one page's slow load
    /// never holds another's.
    elements: tokio::sync::Mutex<Vec<(f64, f64)>>,
    listen: tokio::task::JoinHandle<()>,
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.listen.abort();
    }
}

/// The pages the agents opened. The list's lock is held only to find, add or take away a page.
#[derive(Default)]
pub struct Tabs {
    /// Shared with the call working on a page, which holds it past the list's lock.
    open: Mutex<Vec<Arc<Tab>>>,
    next: AtomicU32,
}

impl Tabs {
    /// Page `n`, when conversation `owner`'s agent opened it.
    fn of(&self, owner: &str, n: u32) -> Option<Arc<Tab>> {
        self.open
            .lock()
            .iter()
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

    async fn open_for(
        &self,
        tabs: &Tabs,
        owner: &str,
        url: &str,
        page: Option<u32>,
    ) -> Result<Say, CdpError> {
        if url.is_empty() {
            return Ok(Say::text("browser_open takes an address."));
        }
        let tab = match page {
            Some(n) => {
                let Some(tab) = tabs.of(owner, n) else {
                    return Ok(no_page(n));
                };
                let mut elements = tab.elements.lock().await;
                self.navigate(&tab.page, url).await?;
                elements.clear();
                drop(elements);
                tab
            }
            None => {
                // A blank page first, listened to before it goes anywhere: its console and its
                // requests are heard from their first line on.
                let page = self.open("about:blank").await?;
                // Shared with the task that listens to it.
                let heard = Arc::default();
                let listen = match self.listen(&page, Arc::clone(&heard)).await {
                    Ok(listen) => listen,
                    Err(e) => {
                        // Never left open with no one to close it.
                        let _ = self.close(&page).await;
                        return Err(e);
                    }
                };
                let _ = self.on(&page, "Network.enable", json!({})).await;
                let n = tabs.next.fetch_add(1, Ordering::Relaxed) + 1;
                // Shared: the list keeps it, this call works on it.
                let tab = Arc::new(Tab {
                    n,
                    // Owned: the tab keeps its conversation's id.
                    owner: owner.to_string(),
                    page,
                    heard,
                    elements: tokio::sync::Mutex::default(),
                    listen,
                });
                tabs.open.lock().push(Arc::clone(&tab));
                self.navigate(&tab.page, url).await?;
                tab
            }
        };
        let n = tab.n;
        let _working = tab.elements.lock().await;
        self.loaded(&tab.page).await;
        let title = self.eval(&tab.page, "document.title").await?;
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
        let mut elements = tab.elements.lock().await;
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
                match lines.is_empty() {
                    true => "No element to act on in sight.".into(),
                    false => lines.join("\n"),
                }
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
        let mut elements = tab.elements.lock().await;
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
    async fn eval(&self, page: &Page, expression: &str) -> Result<Value, CdpError> {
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
    async fn key(&self, page: &Page, key: &str) -> Result<(), CdpError> {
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
            let mut event =
                json!({ "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code });
            if kind == "keyDown" && !text.is_empty() {
                event["text"] = json!(text);
            }
            self.on(page, "Input.dispatchKeyEvent", event).await?;
        }
        Ok(())
    }

    /// A task that keeps what `page` says in its console and the requests it makes, as they
    /// come.
    async fn listen(
        &self,
        page: &Page,
        heard: Arc<Mutex<Heard>>,
    ) -> Result<tokio::task::JoinHandle<()>, CdpError> {
        let mut events = self.cdp().await?.events();
        // Owned: the task outlives the call.
        let session = page.session.clone();
        Ok(tokio::spawn(async move {
            loop {
                let e = match events.recv().await {
                    Ok(e) => e,
                    // Lagged: the oldest are skipped, the latest still come.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                };
                if e.session.as_deref() != Some(session.as_str()) {
                    continue;
                }
                if let Some(line) = said(&e.method, &e.params) {
                    let mut h = heard.lock();
                    match e.method.starts_with("Network.") {
                        true => Heard::keep(&mut h.requests, line),
                        false => Heard::keep(&mut h.console, line),
                    }
                }
            }
        }))
    }
}

/// What an event of a page says, as a line of its console or of its requests (None: neither).
fn said(method: &str, p: &Value) -> Option<String> {
    fn s(v: Option<&Value>) -> &str {
        v.and_then(Value::as_str).unwrap_or_default()
    }
    match method {
        "Runtime.consoleAPICalled" => {
            // Allocated: the line, once an event.
            let args: Vec<String> = p
                .get("args")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|a| match a.get("value") {
                    Some(Value::String(v)) => v.clone(),
                    Some(v) => v.to_string(),
                    None => s(a.get("description")).to_string(),
                })
                .collect();
            Some(format!("{}: {}", s(p.get("type")), args.join(" ")))
        }
        "Runtime.exceptionThrown" => Some(format!(
            "error: {}",
            s(p.pointer("/exceptionDetails/exception/description"))
                .lines()
                .next()
                .filter(|l| !l.is_empty())
                .unwrap_or(s(p.pointer("/exceptionDetails/text")))
        )),
        "Network.requestWillBeSent" => Some(format!(
            "{} {}",
            s(p.pointer("/request/method")),
            s(p.pointer("/request/url"))
        )),
        "Network.responseReceived" => Some(format!(
            "{} {}",
            p.pointer("/response/status")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            s(p.pointer("/response/url"))
        )),
        "Network.loadingFailed" => Some(format!("failed: {}", s(p.get("errorText")))),
        _ => None,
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
