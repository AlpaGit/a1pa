//! The browser started without a window, its own profile under a1pa's data folder, its DevTools
//! endpoint read from the file it writes there (`DevToolsActivePort`); ended with a1pa's handle
//! on it.

use std::path::Path;
use std::time::{Duration, Instant};

use super::cdp::CdpError;

/// How long a browser may take to say where it listens.
const START: Duration = Duration::from_secs(20);
/// Between two reads of its file meanwhile.
const POLL: Duration = Duration::from_millis(50);

/// A browser a1pa started: ended when this goes.
pub struct Running {
    child: std::process::Child,
    /// Where its DevTools endpoint listens: `ws://127.0.0.1:<port><path>`.
    pub port: u16,
    pub path: String,
}

impl Running {
    /// Browser.close has already requested a profile flush. Wait cooperatively on the engine
    /// runtime; if Chromium is stuck, the existing Drop still kills and reaps this child.
    pub(super) async fn finish(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) if Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Ok(None) => return,
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Its pages' processes watch it and end with it.
        let _ = self.child.kill();
        let _ = self.child.wait();
        alpaa_connectors::release_process(&self.child);
    }
}

/// Starts `exe` without a window, on the profile in `profile`, and waits for its endpoint.
pub async fn launch(exe: &Path, profile: &Path) -> Result<Running, CdpError> {
    // Chromium requires an absolute profile even when a front end was given a relative data folder.
    let profile = std::path::absolute(profile).map_err(|e| CdpError::Gone(e.to_string()))?;
    std::fs::create_dir_all(&profile).map_err(|e| CdpError::Gone(e.to_string()))?;
    let active = profile.join("DevToolsActivePort");
    // One a crash left would name a port nobody listens on.
    let _ = std::fs::remove_file(&active);
    let mut cmd = std::process::Command::new(exe);
    cmd.args([
        "--headless=new",
        "--remote-debugging-port=0",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-background-networking",
        // Drawn without the GPU: headless, its compositor otherwise sends no screencast frame
        // on Windows, even for a moving page (Edge 158: none in 1.5 s; one only when a resize or
        // a capture forces it). Software drawing also costs less here: a moving page streamed
        // for 5 s took 0.70 s of processor time against 2.56 s with the GPU, for 53 frames
        // against 22, and less memory.
        "--disable-gpu",
    ])
    // Allocated: the profile's argument, once a launch.
    .arg(format!("--user-data-dir={}", profile.display()))
    .arg("about:blank")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashes.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let child = cmd.spawn().map_err(|e| CdpError::Gone(e.to_string()))?;
    // A headless browser and all its helpers end even if the app is killed or crashes.
    alpaa_connectors::guard_process(&child);
    let mut running = Running {
        child,
        port: 0,
        path: String::new(),
    };
    let start = Instant::now();
    loop {
        if let Some((port, path)) = std::fs::read_to_string(&active)
            .ok()
            .and_then(|text| active_port(&text))
        {
            running.port = port;
            running.path = path;
            return Ok(running);
        }
        if let Ok(Some(status)) = running.child.try_wait() {
            // Allocated: said once.
            return Err(CdpError::Gone(format!(
                "the browser ended at once ({status})"
            )));
        }
        if start.elapsed() > START {
            return Err(CdpError::Timeout);
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The port and the path a browser's `DevToolsActivePort` says, once both are written.
pub fn active_port(text: &str) -> Option<(u16, String)> {
    let mut lines = text.lines().map(str::trim);
    let port = lines.next()?.parse().ok().filter(|p| *p > 0)?;
    let path = lines.next().filter(|p| p.starts_with('/'))?;
    // Owned: kept with the running browser.
    Some((port, path.to_string()))
}
