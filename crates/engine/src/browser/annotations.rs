//! A selected region and its note join the existing durable draft attachments. They use the
//! content-addressed file store, without a second gallery or a duplicate screenshot on disk.

use super::CdpError;
use base64::Engine as _;
use serde_json::json;
use std::sync::Arc;

impl crate::Inner {
    pub(super) async fn browser_annotate(
        self: &Arc<Self>,
        owner: &str,
        page: u32,
        area: [f64; 4],
        note: String,
    ) -> Result<(), CdpError> {
        let [x, y, width, height] = area;
        if !area.iter().all(|n| n.is_finite()) || x < 0. || y < 0. || width <= 0. || height <= 0. {
            return Err(CdpError::Said("Select a region of the page first.".into()));
        }
        let tab = self
            .browser_tabs
            .of(owner, page)
            .ok_or_else(|| CdpError::Said("The page was closed.".into()))?;
        let _working = tab.elements.lock().await;
        let metrics = self
            .browser
            .on(&tab.page, "Page.getLayoutMetrics", json!({}))
            .await?;
        let viewport = metrics
            .get("cssVisualViewport")
            .ok_or_else(|| CdpError::Said("No page viewport for this region.".into()))?;
        let page_x = viewport["pageX"]
            .as_f64()
            .ok_or_else(|| CdpError::Said("No horizontal page position.".into()))?;
        let page_y = viewport["pageY"]
            .as_f64()
            .ok_or_else(|| CdpError::Said("No vertical page position.".into()))?;
        let watching = {
            let shown = tab.presentation.lock();
            !shown.viewers.is_empty()
                && !shown
                    .recording
                    .as_ref()
                    .is_some_and(super::recording::Capture::running)
        };
        // A clipped capture otherwise leaks a cropped frame into Chromium's active screencast.
        if watching {
            self.browser.screencast(&tab, false).await?;
        }
        let image = self
            .browser
            .on(
                &tab.page,
                "Page.captureScreenshot",
                json!({
                    "format":"png", "captureBeyondViewport":false,
                    "clip":{"x":x+page_x,"y":y+page_y,"width":width,"height":height,"scale":1}
                }),
            )
            .await;
        if watching {
            let _ = self.browser.screencast(&tab, true).await;
        }
        let image = image?;
        let bytes = image
            .get("data")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| CdpError::Said("The browser returned no capture.".into()))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(bytes)
            .map_err(|e| CdpError::Said(e.to_string()))?;
        // Owned description names the exact source and region even after the page changes.
        let text = format!(
            "Page: {}\nRegion: x={x}, y={y}, width={width}, height={height}\n\n{note}",
            tab.presentation.lock().url
        );
        // Shared with the disk worker; no file IO blocks the engine's async executor.
        let inner = Arc::clone(self);
        let files = tokio::task::spawn_blocking(move || {
            // Two content-addressed attachments, allocated once per explicit annotation.
            let mut files = Vec::with_capacity(2);
            for (name, bytes) in [
                ("browser-region.png", bytes.as_slice()),
                ("browser-annotation.txt", text.as_bytes()),
            ] {
                let id = inner
                    .files
                    .put(bytes)
                    .map_err(|e| CdpError::Said(e.to_string()))?;
                files.push(crate::conversations::Attachment {
                    id,
                    name: name.to_owned(),
                });
            }
            Ok::<_, CdpError>(files)
        })
        .await
        .map_err(|e| CdpError::Said(e.to_string()))??;
        self.convs.lock().update(owner, |m| {
            for file in files {
                if !m.files.iter().any(|f| f.id == file.id) {
                    m.files.push(file);
                }
            }
        });
        self.emit_conversations();
        Ok(())
    }
}
