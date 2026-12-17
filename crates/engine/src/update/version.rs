//! Which version this build is, and which one is newer. A build carries its version when it is
//! made to be installed (`A1PA_VERSION`, set by the release workflow and by `tools/install.ps1`):
//! `X.Y.N`, N the count of the commits of main up to it (each push on main is a release). The
//! builds made before that numbering said `X.Y.Z-dev.N`, with the same N: read as `X.Y.N`, where
//! they stand among the releases, so the first release after them is newer.

use std::cmp::Ordering;

/// The version this build carries; None for a build made without one (a build of the workspace,
/// run from its build folder), which never updates itself.
const CARRIED: Option<&str> = option_env!("A1PA_VERSION");

/// A version, as a build or a release names it.
#[derive(Debug, PartialEq, Eq)]
pub struct Version<'a> {
    /// X.Y.Z.
    core: [u64; 3],
    pre: Pre<'a>,
}

/// What follows X.Y.Z.
#[derive(Debug, PartialEq, Eq)]
enum Pre<'a> {
    /// A release.
    None,
    /// A tagged pre-release (`1.2.0-rc.1`): on the releases' line, before X.Y.Z itself.
    Other(&'a str),
}

impl<'a> Version<'a> {
    /// `X.Y.Z`, `X.Y.Z-dev.N` (read as `X.Y.N`) or `X.Y.Z-<pre>`; None for anything else.
    pub fn parse(said: &'a str) -> Option<Version<'a>> {
        let (core, pre) = match said.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (said, None),
        };
        let mut parts = core.split('.');
        let mut number = || parts.next()?.parse::<u64>().ok();
        let mut core = [number()?, number()?, number()?];
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Pre::None,
            Some(pre) => match pre.strip_prefix("dev.") {
                // A build of the earlier numbering: its count of commits is its third number.
                Some(n) => {
                    core[2] = n.parse().ok()?;
                    Pre::None
                }
                None if !pre.is_empty() => Pre::Other(pre),
                None => return None,
            },
        };
        Some(Version { core, pre })
    }

    /// Whether `other` is a newer version: a greater X.Y.Z, or X.Y.Z itself after one of its
    /// pre-releases (two pre-releases of one X.Y.Z are not ordered here: `releases/latest` only
    /// offers releases).
    pub fn older_than(&self, other: &Version<'_>) -> bool {
        match self.core.cmp(&other.core) {
            Ordering::Less => true,
            Ordering::Greater => false,
            Ordering::Equal => matches!(self.pre, Pre::Other(_)) && matches!(other.pre, Pre::None),
        }
    }
}

/// This build's version, as it can be compared; None when it carries none, or one that does not
/// read.
pub fn own() -> Option<Version<'static>> {
    Version::parse(CARRIED?)
}

/// This build's version as the interfaces show it: the one it carries, else the workspace's.
pub fn shown() -> &'static str {
    CARRIED.unwrap_or(env!("CARGO_PKG_VERSION"))
}
