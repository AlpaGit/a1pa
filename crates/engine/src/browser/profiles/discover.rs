//! Installed profile metadata, without opening any cookie database.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Copied only into front-end snapshots, whose lifetime is independent of discovery.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub label: String,
}

// Copied as a scalar while inspecting a source, without owning any cookie or path data.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Chromium,
    Firefox,
}

pub(super) struct Source {
    pub profile: Profile,
    pub database: PathBuf,
    #[cfg(windows)]
    pub root: PathBuf,
    pub kind: Kind,
    #[cfg(not(windows))]
    pub secret: &'static str,
}

pub(super) fn installed() -> Vec<Source> {
    // One small metadata list per explicit discovery, never a permanent source index on disk.
    let mut sources = Vec::new();
    let Some(base) = directories::BaseDirs::new() else {
        return sources;
    };
    // The same user data folders the shared browser looks in for the user's own browser.
    for root in crate::browser::user::roots() {
        chromium(
            &mut sources,
            root.browser.name(),
            &root.dir,
            secret(root.browser),
        );
    }
    #[cfg(windows)]
    firefox(&mut sources, &base.data_dir().join("Mozilla/Firefox"));
    #[cfg(target_os = "linux")]
    {
        firefox(&mut sources, &base.home_dir().join(".mozilla/firefox"));
        firefox(
            &mut sources,
            &base.home_dir().join("snap/firefox/common/.mozilla/firefox"),
        );
        firefox(
            &mut sources,
            &base
                .home_dir()
                .join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
        );
    }
    #[cfg(target_os = "macos")]
    firefox(
        &mut sources,
        &base.home_dir().join("Library/Application Support/Firefox"),
    );
    sources.sort_unstable_by(|a, b| a.profile.label.cmp(&b.profile.label));
    sources.dedup_by(|a, b| a.profile.id == b.profile.id);
    sources
}

/// The name a Chromium browser keeps its cookie key under in the system's secret store (unused
/// on Windows, where the key is in the browser's `Local State`).
fn secret(browser: crate::browser::Installed) -> &'static str {
    use crate::browser::Installed;
    #[cfg(target_os = "macos")]
    match browser {
        Installed::Chrome => "Chrome",
        Installed::Chromium => "Chromium",
        Installed::Edge => "Microsoft Edge",
        Installed::Brave => "Brave",
        Installed::Vivaldi => "Vivaldi",
        Installed::Opera => "Opera",
    }
    #[cfg(not(target_os = "macos"))]
    match browser {
        Installed::Chrome => "chrome",
        Installed::Chromium => "chromium",
        Installed::Edge => "microsoft-edge",
        Installed::Brave => "brave",
        Installed::Vivaldi => "vivaldi",
        Installed::Opera => "opera",
    }
}

fn add(
    out: &mut Vec<Source>,
    browser: &str,
    name: &str,
    database: PathBuf,
    _root: &Path,
    kind: Kind,
    _secret: &'static str,
) {
    if !database.is_file() {
        return;
    }
    // Owned labels and opaque IDs survive the filesystem iterator and cross the host protocol.
    // Paths themselves remain in this worker, never in front-end or model snapshots.
    let hash = Sha256::digest(database.as_os_str().as_encoded_bytes());
    out.push(Source {
        profile: Profile {
            id: format!("{hash:x}"),
            label: format!("{browser}: {name}"),
        },
        database,
        // Windows Local State lives above the selected profile; its path survives discovery.
        #[cfg(windows)]
        root: _root.to_path_buf(),
        kind,
        #[cfg(not(windows))]
        secret: _secret,
    });
}

pub(super) fn chromium(out: &mut Vec<Source>, browser: &str, root: &Path, secret: &'static str) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != "Default" && !name.starts_with("Profile ") {
            continue;
        }
        let directory = entry.path();
        let network = directory.join("Network/Cookies");
        let database = if network.is_file() {
            network
        } else {
            directory.join("Cookies")
        };
        add(out, browser, &name, database, root, Kind::Chromium, secret);
    }
    // Opera's default profile lives directly in its user data folder.
    let network = root.join("Network/Cookies");
    let database = if network.is_file() {
        network
    } else {
        root.join("Cookies")
    };
    add(
        out,
        browser,
        "Default",
        database,
        root,
        Kind::Chromium,
        secret,
    );
}

pub(super) fn firefox(out: &mut Vec<Source>, root: &Path) {
    let Ok(ini) = std::fs::read_to_string(root.join("profiles.ini")) else {
        return;
    };
    let mut section = false;
    let mut path = "";
    let mut name = "";
    let mut relative = true;
    let flush = |out: &mut Vec<Source>, section: bool, path: &str, name: &str, relative: bool| {
        if !section || path.is_empty() {
            return;
        }
        // Profile paths come from Firefox's metadata, including user-selected external paths.
        let directory = if relative {
            root.join(path)
        } else {
            PathBuf::from(path)
        };
        add(
            out,
            "Firefox",
            if name.is_empty() { path } else { name },
            directory.join("cookies.sqlite"),
            root,
            Kind::Firefox,
            "",
        );
    };
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            flush(out, section, path, name, relative);
            section = line.starts_with("[Profile");
            path = "";
            name = "";
            relative = true;
        } else if let Some(value) = line.strip_prefix("Path=") {
            path = value;
        } else if let Some(value) = line.strip_prefix("Name=") {
            name = value;
        } else if let Some(value) = line.strip_prefix("IsRelative=") {
            relative = value != "0";
        }
    }
    flush(out, section, path, name, relative);
}
