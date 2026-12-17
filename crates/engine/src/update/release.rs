//! What a release offers, read in GitHub's answer for one release (REST, `releases/tags/dev` or
//! `releases/latest`): the Windows installer of a newer version on this build's line, where to
//! fetch it, and the release's `SHA256SUMS.txt`, which gives its SHA-256.

use std::borrow::Cow;

use serde::Deserialize;

use super::version::Version;

/// The file of a release that holds the SHA-256 of the others, as `sha256sum` writes them.
pub(super) const SUMS: &str = "SHA256SUMS.txt";

/// The pre-release that the builds of main replace one after the other, then the latest release.
pub(super) const MAIN_URL: &str = "https://api.github.com/repos/AlpaGit/a1pa/releases/tags/dev";
pub(super) const LATEST_URL: &str = "https://api.github.com/repos/AlpaGit/a1pa/releases/latest";

/// A newer version a release offers. Owned: kept across the download, after the answer it was
/// read in is gone.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Offer {
    pub(super) version: String,
    /// The installer's file name, where it is fetched, and its size as the release says it.
    pub(super) setup: String,
    pub(super) setup_url: String,
    pub(super) size: u64,
    pub(super) sums_url: String,
}

#[derive(Deserialize)]
struct Seen<'a> {
    #[serde(borrow)]
    assets: Vec<Asset<'a>>,
}

#[derive(Deserialize)]
struct Asset<'a> {
    #[serde(borrow)]
    name: Cow<'a, str>,
    #[serde(borrow)]
    browser_download_url: Cow<'a, str>,
    size: u64,
}

/// The processor's word in the installers' names; None where none is made.
pub(super) fn arch() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("x64"),
        _ => None,
    }
}

/// The version an installer's file name carries (`a1pa-<version>-windows-<arch>-setup.exe`).
fn version_of<'a>(name: &'a str, arch: &str) -> Option<&'a str> {
    let rest = name.strip_prefix("a1pa-")?.strip_suffix("-setup.exe")?;
    rest.strip_suffix(arch)?.strip_suffix("-windows-")
}

/// What `answer` offers to a build of version `own`: its installer when it carries a newer
/// version, and the file of the sums is there. Err: not a release as GitHub says one.
pub(super) fn offer(answer: &[u8], own: &Version<'_>) -> Result<Option<Offer>, serde_json::Error> {
    let seen: Seen<'_> = serde_json::from_slice(answer)?;
    let Some(arch) = arch() else {
        return Ok(None);
    };
    let Some(sums) = seen.assets.iter().find(|a| a.name == SUMS) else {
        return Ok(None);
    };
    let newer = seen.assets.iter().find_map(|a| {
        let version = version_of(&a.name, arch)?;
        Version::parse(version)
            .is_some_and(|v| own.older_than(&v))
            .then_some((version, a))
    });
    // Owned: the offer outlives the answer (see `Offer`).
    Ok(newer.map(|(version, a)| Offer {
        version: version.to_owned(),
        setup: String::from(&*a.name),
        setup_url: String::from(&*a.browser_download_url),
        size: a.size,
        sums_url: String::from(&*sums.browser_download_url),
    }))
}

/// The SHA-256 the sums give `name`, in hex: `<hex>  <name>` (or `<hex> *<name>`, a file read as
/// binary), one line per file.
pub(super) fn sum_of<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hex, file) = line.trim_end().split_once(' ')?;
        let file = file.trim_start_matches(' ');
        let file = file.strip_prefix('*').unwrap_or(file);
        (file == name && hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some(hex)
    })
}
