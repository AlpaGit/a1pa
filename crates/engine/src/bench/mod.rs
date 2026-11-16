//! The application's private desktop shared by the panel and the fixed MCP tools. Frames only
//! cross an interface boundary when requested; the bench adds no files or image archive.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{Engine, Inner};

pub mod said;
#[cfg(test)]
mod tests;
pub(crate) mod tools;
pub use alpaa_connectors::bench::{ARG, Command, Window, available, has_windows, launch};

/// Registers this binary's helper entry point, before the engine starts any agents.
pub fn serve() {
    alpaa_connectors::bench::serve(crate::versions::own_exe);
}

/// Copied between the runtime and a front end. The image bytes are shared rather than copied.
#[derive(Clone, Serialize, Deserialize)]
pub struct Frame {
    pub window: u64,
    pub width: u32,
    pub height: u32,
    #[serde(with = "bytes")]
    pub png: Arc<Vec<u8>>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("window", &self.window)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("png_bytes", &self.png.len())
            .finish()
    }
}

/// Owned interface snapshot; only the selected window has a new image.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub available: bool,
    pub windows: Vec<Window>,
    pub frame: Option<Frame>,
}

impl crate::config::Config {
    pub fn apps_on_desktop(&self) -> bool {
        !available() || self.agent_apps_on_desktop == Some(true)
    }
}

/// Unknown config shapes remain in Unknown; this version uses its documented default.
pub(crate) fn read_desktop<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<Option<bool>, D::Error> {
    let raw = toml::Value::deserialize(de)?;
    Ok(raw.as_bool())
}

impl Engine {
    /// Performs one panel action off the UI thread. List does not create a desktop or launch
    /// anything; capture is only requested while an interface actually shows the selected app.
    pub fn bench(&self, owner: &str, command: Command) -> Result<Snapshot, String> {
        futures::executor::block_on(self.bench_command(owner, command))
    }

    pub async fn bench_command(&self, owner: &str, command: Command) -> Result<Snapshot, String> {
        if self
            .inner
            .convs
            .lock()
            .get(owner)
            .is_none_or(|m| m.trashed.is_some())
        {
            // Owned error crosses the protocol boundary.
            return Err(said::missing_chat().to_owned());
        }
        // Owned id: the blocking Windows operation outlives this callback's borrowed string.
        let owner = owner.to_owned();
        self.inner
            .rt
            .spawn_blocking(move || perform(&owner, &command))
            .await
            .map_err(|e| e.to_string())?
    }
}

fn perform(owner: &str, command: &Command) -> Result<Snapshot, String> {
    use alpaa_connectors::bench;
    let frame = match command {
        Command::Capture { window } => {
            let f = bench::capture(owner, *window).map_err(|e| e.to_string())?;
            // Shared across UI/runtime threads. Moving the PNG into Arc avoids a pixel copy.
            Some(Frame {
                window: f.window,
                width: f.width,
                height: f.height,
                png: Arc::new(f.png),
            })
        }
        Command::List => None,
        action => {
            bench::act(owner, action).map_err(|e| match e.kind() {
                // These two targeted input outcomes have shared words; OS diagnostics stay intact.
                std::io::ErrorKind::Unsupported => said::key_unsupported().to_owned(),
                std::io::ErrorKind::WouldBlock => said::focus_pending().to_owned(),
                _ => e.to_string(),
            })?;
            None
        }
    };
    let mut windows = bench::windows(owner).map_err(|e| e.to_string())?;
    for window in &mut windows {
        window.title = crate::words::plain(&window.title);
    }
    Ok(Snapshot {
        available: bench::available(),
        windows,
        frame,
    })
}

impl Inner {
    pub(crate) async fn bench_answer(
        &self,
        owner: &str,
        name: &str,
        args: &serde_json::Value,
    ) -> alpaa_core::Say {
        let command = match tools::read(name, args) {
            Ok(command) => command,
            Err(error) => return alpaa_core::Say::text(error),
        };
        // Owned id and command: they move to the blocking desktop operation once per tool call.
        let owner = owner.to_owned();
        let result = self
            .rt
            .spawn_blocking(move || perform(&owner, &command))
            .await;
        match result {
            Ok(Ok(snapshot)) => tools::answer(snapshot),
            Ok(Err(error)) => alpaa_core::Say::text(format!("error: {error}")),
            Err(error) => alpaa_core::Say::text(format!("error: {error}")),
        }
    }
}

mod bytes {
    use super::*;
    use base64::Engine as _;

    pub fn serialize<S: serde::Serializer>(
        bytes: &Arc<Vec<u8>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        // One encoded wire payload; the local image remains shared and never base64 decoded.
        serializer
            .serialize_str(&base64::engine::general_purpose::STANDARD.encode(bytes.as_slice()))
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Arc<Vec<u8>>, D::Error> {
        let text = String::deserialize(de)?;
        // One decoded buffer shared with the client image, not cloned on every read.
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .map(Arc::new)
            .map_err(serde::de::Error::custom)
    }
}
