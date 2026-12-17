//! Which version this build is, and which one is newer. A build carries its version when it is
//! made to be installed (`A1PA_VERSION`, set by the release workflow and by `tools/install.ps1`):
//! `X.Y.Z` for a tag `vX.Y.Z`, `X.Y.Z-dev.N` for a build of main, N the count of its commits.
//! The two never cross: a build of main follows main's builds (by N alone), a tagged one follows
//! the releases (by X.Y.Z), so a version never goes back to the other line on its own.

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
    /// A build of main: its count of commits.
    Dev(u64),
    /// A tagged pre-release (`1.2.0-rc.1`): on the releases' line, before X.Y.Z itself.
    Other(&'a str),
}

impl<'a> Version<'a> {
    /// `X.Y.Z`, `X.Y.Z-dev.N` or `X.Y.Z-<pre>`; None for anything else.
    pub fn parse(said: &'a str) -> Option<Version<'a>> {
        let (core, pre) = match said.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (said, None),
        };
        let mut parts = core.split('.');
        let mut number = || parts.next()?.parse::<u64>().ok();
        let core = [number()?, number()?, number()?];
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Pre::None,
            Some(pre) => match pre.strip_prefix("dev.") {
                Some(n) => Pre::Dev(n.parse().ok()?),
                None if !pre.is_empty() => Pre::Other(pre),
                None => return None,
            },
        };
        Some(Version { core, pre })
    }

    /// Whether it is a build of main (it follows main's builds).
    pub fn of_main(&self) -> bool {
        matches!(self.pre, Pre::Dev(_))
    }

    /// Whether `other` is a newer version on this one's line: a later build of main for a build
    /// of main, a later release for a release. Never one of the other line.
    pub fn older_than(&self, other: &Version<'_>) -> bool {
        match (&self.pre, &other.pre) {
            (Pre::Dev(own), Pre::Dev(theirs)) => theirs > own,
            (Pre::Dev(_), _) | (_, Pre::Dev(_)) => false,
            // A release comes after its own pre-releases; two pre-releases of one X.Y.Z are not
            // ordered here (the releases' line only offers releases).
            _ => match self.core.cmp(&other.core) {
                Ordering::Less => true,
                Ordering::Greater => false,
                Ordering::Equal => {
                    matches!(self.pre, Pre::Other(_)) && matches!(other.pre, Pre::None)
                }
            },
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
