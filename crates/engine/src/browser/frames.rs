//! Latest-frame storage and CDP acknowledgements, independent of the consumer's speed.

use std::sync::Arc;

use base64::Engine as _;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::interface::Presentation;
use super::{Cdp, answer::Tab};

/// Decode on the socket reader before broadcasting any metadata: a slow title query or UI
/// cannot retain encoded frame history. Replacing the one slot releases the previous JPEG.
pub(super) fn image(presentation: &Mutex<Presentation>, params: &Value) {
    if let Some(data) = params.get("data").and_then(Value::as_str)
        && let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(data)
    {
        let mut shown = presentation.lock();
        shown.picture.serial = shown.picture.serial.wrapping_add(1);
        // Shared across engine/UI threads; replacing this Arc keeps no frame queue.
        shown.picture.jpeg = Some(Arc::new(jpeg));
        shown.picture.width = params
            .pointer("/metadata/deviceWidth")
            .and_then(Value::as_f64)
            .unwrap_or(0.);
        shown.picture.height = params
            .pointer("/metadata/deviceHeight")
            .and_then(Value::as_f64)
            .unwrap_or(0.);
    }
}

impl Tab {
    /// The notification is armed before looking at control, so handing back cannot be lost.
    pub(super) async fn agent_access(&self) -> tokio::sync::MutexGuard<'_, Vec<(f64, f64)>> {
        loop {
            let released = self.released.notified();
            tokio::pin!(released);
            released.as_mut().enable();
            let guard = self.elements.lock().await;
            if !self.controlled.load(std::sync::atomic::Ordering::Acquire) {
                return guard;
            }
            drop(guard);
            released.await;
        }
    }
}

pub(super) async fn event(
    cdp: &Cdp,
    session: &str,
    presentation: &Mutex<Presentation>,
    method: &str,
    params: &Value,
) {
    if method == "Page.loadEventFired"
        && let Ok(info) = cdp
            .call(
                Some(session),
                "Runtime.evaluate",
                json!({
                    "expression":"({title:document.title,url:location.href})", "returnByValue":true
                }),
            )
            .await
        && let Some(info) = info.pointer("/result/value")
    {
        let mut shown = presentation.lock();
        if let Some(title) = info.get("title").and_then(Value::as_str) {
            shown.title.clear();
            shown.title.push_str(title);
        }
        if let Some(url) = info.get("url").and_then(Value::as_str) {
            shown.url.clear();
            shown.url.push_str(url);
        }
    }
    let mut shown = presentation.lock();
    match method {
        "Page.frameStartedLoading" => shown.loading = true,
        "Page.frameStoppedLoading" | "Page.loadEventFired" => shown.loading = false,
        "Page.frameNavigated" if params.pointer("/frame/parentId").is_none() => {
            if let Some(url) = params.pointer("/frame/url").and_then(Value::as_str) {
                // Reuse the URL buffer across navigation events.
                shown.url.clear();
                shown.url.push_str(url);
            }
        }
        "Page.navigatedWithinDocument" => {
            if let Some(url) = params.get("url").and_then(Value::as_str) {
                shown.url.clear();
                shown.url.push_str(url);
            }
        }
        _ => {}
    }
}
