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
    #[cfg(windows)]
    {
        let local = base.data_local_dir();
        for (name, path, secret) in [
            ("Chrome", "Google/Chrome/User Data", "chrome"),
            ("Edge", "Microsoft/Edge/User Data", "microsoft-edge"),
            ("Brave", "BraveSoftware/Brave-Browser/User Data", "brave"),
            ("Chromium", "Chromium/User Data", "chromium"),
            ("Vivaldi", "Vivaldi/User Data", "vivaldi"),
        ] {
            chromium(&mut sources, name, &local.join(path), secret);
        }
        chromium(
            &mut sources,
            "Opera",
            &base.data_dir().join("Opera Software/Opera Stable"),
            "opera",
        );
        firefox(&mut sources, &base.data_dir().join("Mozilla/Firefox"));
    }
    #[cfg(target_os = "linux")]
    {
        let config = base.config_dir();
        for (name, path, secret) in [
            ("Chrome", "google-chrome", "chrome"),
            ("Chromium", "chromium", "chromium"),
            ("Edge", "microsoft-edge", "microsoft-edge"),
            ("Brave", "BraveSoftware/Brave-Browser", "brave"),
            ("Vivaldi", "vivaldi", "vivaldi"),
            ("Opera", "opera", "opera"),
        ] {
            chromium(&mut sources, name, &config.join(path), secret);
        }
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
    {
        let support = base.home_dir().join("Library/Application Support");
        for (name, path, secret) in [
            ("Chrome", "Google/Chrome", "Chrome"),
            ("Chromium", "Chromium", "Chromium"),
            ("Edge", "Microsoft Edge", "Microsoft Edge"),
            ("Brave", "BraveSoftware/Brave-Browser", "Brave"),
            ("Vivaldi", "Vivaldi", "Vivaldi"),
            ("Opera", "com.operasoftware.Opera", "Opera"),
        ] {
            chromium(&mut sources, name, &support.join(path), secret);
        }
        firefox(&mut sources, &support.join("Firefox"));
    }
    sources.sort_unstable_by(|a, b| a.profile.label.cmp(&b.profile.label));
    sources.dedup_by(|a, b| a.profile.id == b.profile.id);
    sources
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
