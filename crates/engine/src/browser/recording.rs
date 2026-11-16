//! Chromium encodes the tab itself. Only one bounded chunk crosses CDP at a time; the finished
//! MP4 is adopted by the existing content-addressed attachment store, without a second copy.

use base64::Engine as _;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::io::AsyncWriteExt as _;

use super::{Browser, CdpError, answer::Tab};

pub(super) struct Capture {
    stream: String,
    script: Option<String>,
    stopped: bool,
    preview: Option<tokio::task::JoinHandle<()>>,
}

impl Capture {
    pub(super) fn running(&self) -> bool {
        !self.stopped
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(task) = self.preview.take() {
            task.abort();
        }
    }
}

pub(super) struct Recordings {
    files: crate::files::Store,
    completed: parking_lot::Mutex<Vec<(String, crate::files::Attachment)>>,
}

impl Recordings {
    pub fn new(data: &std::path::Path) -> Self {
        Self {
            files: crate::files::Store::new(data),
            completed: parking_lot::Mutex::default(),
        }
    }
}

impl Browser {
    pub(super) async fn record(&self, tab: &Arc<Tab>, active: bool) -> Result<(), CdpError> {
        if !active {
            return self.finish_recording(tab).await;
        }
        if tab.presentation.lock().recording.is_some() {
            return Ok(());
        }
        let cdp = self.cdp().await?;
        let (fps, clicks, keys) = {
            let prefs = self.preferences.read();
            (
                prefs.frame_rate(),
                prefs.record_clicks(),
                prefs.record_keys(),
            )
        };
        self.on(
            &tab.page,
            "Page.setInputVisualization",
            json!({"clicks":clicks}),
        )
        .await?;
        let script = if keys {
            let result = match self
                .on(
                    &tab.page,
                    "Page.addScriptToEvaluateOnNewDocument",
                    json!({"source":KEYS}),
                )
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    self.remove_overlays(tab, None).await;
                    return Err(error);
                }
            };
            let Some(identifier) = result["identifier"].as_str() else {
                self.remove_overlays(tab, None).await;
                return Err(CdpError::Said("No recording overlay identifier.".into()));
            };
            // Owned identifier is needed to remove the overlay from later navigations.
            let id = identifier.to_owned();
            if let Err(error) = self.eval(&tab.page, KEYS).await {
                self.remove_overlays(tab, Some(&id)).await;
                return Err(error);
            }
            Some(id)
        } else {
            None
        };
        // Chromium shares one capturer between screencast and MP4; snapshots remain independent.
        let watching = !tab.presentation.lock().viewers.is_empty();
        if watching && let Err(error) = self.screencast(tab, false).await {
            self.remove_overlays(tab, script.as_deref()).await;
            return Err(error);
        }
        match self
            .on(
                &tab.page,
                "Page.startScreenRecording",
                json!({"frameRate":fps,"audio":false,"captureArea":"target"}),
            )
            .await
        {
            Ok(result) => {
                // Owned stream handle remains valid until the recording has been saved.
                let Some(stream) = result["stream"].as_str() else {
                    let _ = self
                        .on(&tab.page, "Page.stopScreenRecording", json!({}))
                        .await;
                    self.remove_overlays(tab, script.as_deref()).await;
                    if watching {
                        let _ = self.screencast(tab, true).await;
                    }
                    return Err(CdpError::Said("No recording stream.".into()));
                };
                tab.presentation.lock().recording = Some(Capture {
                    stream: stream.to_owned(),
                    script,
                    stopped: false,
                    preview: Some(Self::recording_preview(tab, cdp)),
                });
                Ok(())
            }
            Err(error) => {
                self.remove_overlays(tab, script.as_deref()).await;
                if watching {
                    let _ = self.screencast(tab, true).await;
                }
                Err(error)
            }
        }
    }

    pub(super) async fn finish_recording(&self, tab: &Tab) -> Result<(), CdpError> {
        let Some(mut capture) = tab.presentation.lock().recording.take() else {
            return Ok(());
        };
        tab.presentation.lock().saving_recording = true;
        if !capture.stopped
            && let Err(error) = self
                .on(&tab.page, "Page.stopScreenRecording", json!({}))
                .await
        {
            // Keep the stream available for an explicit retry instead of losing the recording.
            tab.presentation.lock().recording = Some(capture);
            tab.presentation.lock().saving_recording = false;
            return Err(error);
        }
        capture.stopped = true;
        if let Some(task) = capture.preview.take() {
            task.abort();
        }
        self.remove_overlays(tab, capture.script.as_deref()).await;
        if !tab.presentation.lock().viewers.is_empty() {
            let _ = self.screencast(tab, true).await;
        }
        let id = match self.keep_recording(&tab.page, &capture.stream).await {
            Ok(id) => id,
            Err(error) => {
                tab.presentation.lock().recording = Some(capture);
                tab.presentation.lock().saving_recording = false;
                return Err(error);
            }
        };
        let _ = self
            .on(&tab.page, "IO.close", json!({"handle":capture.stream}))
            .await;
        tab.presentation.lock().saving_recording = false;
        // Owned identifiers are queued until the engine joins the attachment to its draft.
        self.recordings.completed.lock().push((
            tab.owner.clone(),
            crate::files::Attachment {
                id,
                name: "browser-recording.mp4".to_owned(),
            },
        ));
        Ok(())
    }

    fn recording_preview(tab: &Arc<Tab>, cdp: Arc<super::Cdp>) -> tokio::task::JoinHandle<()> {
        // Weak ownership prevents the preview task from retaining its closed tab or recording.
        let tab = Arc::downgrade(tab);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                let Some(tab) = tab.upgrade() else {
                    return;
                };
                if tab.presentation.lock().viewers.is_empty() {
                    continue;
                }
                // A clipped annotation or viewport change cannot race this full-page snapshot.
                let _working = tab.elements.lock().await;
                let metrics = cdp
                    .call(Some(&tab.page.session), "Page.getLayoutMetrics", json!({}))
                    .await;
                let image = cdp
                    .call(
                        Some(&tab.page.session),
                        "Page.captureScreenshot",
                        json!({"format":"jpeg","quality":80,"captureBeyondViewport":false}),
                    )
                    .await;
                if let (Ok(metrics), Ok(image)) = (metrics, image)
                    && let (Some(data), Some(width), Some(height)) = (
                        image["data"].as_str(),
                        metrics["cssVisualViewport"]["clientWidth"].as_f64(),
                        metrics["cssVisualViewport"]["clientHeight"].as_f64(),
                    )
                    && let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(data)
                {
                    let mut shown = tab.presentation.lock();
                    shown.picture.serial = shown.picture.serial.wrapping_add(1);
                    // One shared current JPEG, never an image history or a second video.
                    shown.picture.jpeg = Some(Arc::new(jpeg));
                    shown.picture.width = width;
                    shown.picture.height = height;
                }
            }
        })
    }

    async fn remove_overlays(&self, tab: &Tab, script: Option<&str>) {
        let _ = self
            .on(
                &tab.page,
                "Page.setInputVisualization",
                json!({"clicks":false}),
            )
            .await;
        if let Some(identifier) = script {
            let _ = self
                .on(
                    &tab.page,
                    "Page.removeScriptToEvaluateOnNewDocument",
                    json!({"identifier":identifier}),
                )
                .await;
            let _ = self.eval(&tab.page, "window.__a1paRecordingKeys?.()").await;
        }
    }

    async fn keep_recording(&self, page: &super::Page, handle: &str) -> Result<String, CdpError> {
        let files = &self.recordings.files;
        let scratch = files.scratch();
        let result = async {
            tokio::fs::create_dir_all(files.dir())
                .await
                .map_err(io_error)?;
            let mut out = tokio::fs::File::create(&scratch).await.map_err(io_error)?;
            let mut hash = Sha256::new();
            let mut offset = 0u64;
            loop {
                let chunk = self
                    .on(
                        page,
                        "IO.read",
                        json!({"handle":handle,"size":65536,"offset":offset}),
                    )
                    .await?;
                let data = chunk["data"]
                    .as_str()
                    .ok_or_else(|| CdpError::Said("No recording bytes.".into()))?;
                // CDP encodes binary chunks independently, bounded to 64 KiB per response.
                let bytes = if chunk["base64Encoded"].as_bool() == Some(true) {
                    base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .map_err(|e| CdpError::Said(e.to_string()))?
                } else {
                    data.as_bytes().to_vec()
                };
                hash.update(&bytes);
                offset += bytes.len() as u64;
                out.write_all(&bytes).await.map_err(io_error)?;
                if chunk["eof"].as_bool() == Some(true) {
                    break;
                }
                if bytes.is_empty() {
                    return Err(CdpError::Said(
                        "The recording stream did not finish.".into(),
                    ));
                }
            }
            out.sync_data().await.map_err(io_error)?;
            drop(out);
            let mut id = [0; 16];
            id.copy_from_slice(&hash.finalize()[..16]);
            // The adoption only renames an already flushed file, on the disk worker.
            let files = files.clone();
            let path = scratch.clone();
            tokio::task::spawn_blocking(move || files.adopt(&path, &id).map_err(io_error))
                .await
                .map_err(|e| CdpError::Said(e.to_string()))?
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(scratch).await;
        }
        result
    }
}

fn io_error(error: std::io::Error) -> CdpError {
    CdpError::Said(error.to_string())
}

impl crate::Inner {
    pub(crate) fn browser_finish_recordings(self: &std::sync::Arc<Self>) {
        // Only recording tabs cross into the shutdown worker; inactive browsers do no work.
        let tabs: Vec<_> = self
            .browser_tabs
            .open
            .lock()
            .iter()
            .filter(|tab| {
                let shown = tab.presentation.lock();
                shown.recording.is_some() || shown.saving_recording
            })
            .map(std::sync::Arc::clone)
            .collect();
        if tabs.is_empty() && !self.browser.needs_shutdown() {
            return;
        }
        // Shared until Chromium finishes its streams, before the conversation saver flushes.
        let inner = std::sync::Arc::clone(self);
        let (send, receive) = std::sync::mpsc::channel();
        self.rt.spawn(async move {
            for tab in tabs {
                let _working = tab.elements.lock().await;
                if let Err(error) = inner.browser.finish_recording(&tab).await {
                    tracing::warn!("finishing a browser recording: {error}");
                }
            }
            inner.browser_recorded();
            inner.browser.shutdown().await;
            let _ = send.send(());
        });
        if receive
            .recv_timeout(std::time::Duration::from_secs(30))
            .is_err()
        {
            tracing::warn!("browser recording still saving at shutdown");
        }
    }

    pub(super) fn browser_recorded(&self) {
        let completed = std::mem::take(&mut *self.browser.recordings.completed.lock());
        if completed.is_empty() {
            return;
        }
        for (owner, file) in completed {
            self.convs.lock().update(&owner, |meta| {
                if !meta.files.iter().any(|f| f.id == file.id) {
                    meta.files.push(file);
                }
            });
        }
        self.emit_conversations();
    }
}

// Keystrokes stay in the page only while recording. No key history is retained or transmitted.
const KEYS: &str = r#"(() => {
if (window.__a1paRecordingKeys) return;
let node, timer;
const show = e => {
  if (!node) {
    node = document.createElement('div');
    node.style.cssText = 'position:fixed;bottom:16px;left:16px;padding:8px 12px;background:Canvas;color:CanvasText;border:1px solid CanvasText;border-radius:6px;font:14px system-ui;z-index:2147483647;pointer-events:none';
    document.documentElement.append(node);
  }
  node.textContent = [e.ctrlKey?'Ctrl':'',e.altKey?'Alt':'',e.metaKey?'Cmd':'',e.shiftKey?'Shift':'',e.key || e.data || ''].filter(Boolean).join('+');
  node.hidden = false; clearTimeout(timer); timer = setTimeout(() => node.hidden=true, 800);
};
addEventListener('keydown',show,true);
addEventListener('beforeinput',show,true);
window.__a1paRecordingKeys = () => { removeEventListener('keydown',show,true);removeEventListener('beforeinput',show,true);clearTimeout(timer);node?.remove();delete window.__a1paRecordingKeys; };
})()"#;
