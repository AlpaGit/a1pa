//! The Chromium a1pa drives without a window: the machine's own first (Edge, always there on
//! Windows; Chrome or Chromium elsewhere), where its installer puts it or on the PATH.

use std::path::{Path, PathBuf};

/// The machine's browser able to run without a window and speak the DevTools protocol, if any.
pub fn installed() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

/// Where the browsers a1pa can drive are installed, preferred first.
fn candidates() -> Vec<PathBuf> {
    // A handful of paths, once a launch.
    let mut out = Vec::new();
    if cfg!(windows) {
        let under = |var: &str, rest: &str| std::env::var_os(var).map(|d| Path::new(&d).join(rest));
        for (var, rest) in [
            (
                "ProgramFiles(x86)",
                r"Microsoft\Edge\Application\msedge.exe",
            ),
            ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
            ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
            ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
            ("LOCALAPPDATA", r"Google\Chrome\Application\chrome.exe"),
            ("LOCALAPPDATA", r"Chromium\Application\chrome.exe"),
        ] {
            out.extend(under(var, rest));
        }
    } else if cfg!(target_os = "macos") {
        for app in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ] {
            out.push(PathBuf::from(app));
        }
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        for name in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
        ] {
            out.extend(std::env::split_paths(&path).map(|dir| dir.join(name)));
        }
    }
    out
}
