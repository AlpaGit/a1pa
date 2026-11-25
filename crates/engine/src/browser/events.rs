//! Console and request event text is bounded per tab; image acknowledgements never wait for UI.

use super::{Browser, CdpError, Page, answer::Heard};
use parking_lot::Mutex;
use serde_json::Value;
use std::sync::Arc;

impl Browser {
    /// A task that keeps what `page` says in its console and the requests it makes, as they
    /// come.
    pub(super) async fn listen(
        &self,
        page: &Page,
        heard: Arc<Mutex<Heard>>,
        presentation: Arc<Mutex<super::interface::Presentation>>,
    ) -> Result<tokio::task::JoinHandle<()>, CdpError> {
        // Shared: frame acknowledgements use the connection independently of the UI.
        let cdp = self.cdp_for(page).await?;
        // A route owns the session until this listener ends, and unregisters on cancellation.
        let route = cdp.frames(page.session.clone(), &presentation);
        let mut events = cdp.events();
        Ok(tokio::spawn(async move {
            let session = route.session();
            loop {
                let e = match events.recv().await {
                    Ok(e) => e,
                    // Lagged: the oldest are skipped, the latest still come.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                };
                if e.session.as_deref() != Some(session) {
                    continue;
                }
                super::frames::event(&cdp, session, &presentation, &e.method, &e.params).await;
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
