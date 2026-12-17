//! The settings file and the data folder: where they are, and the folders and files inside. And
//! the user's home folder as a1pa reaches it, where each CLI keeps its own folder (`~/.claude`,
//! `~/.codex`, `~/.gemini`): the real one only for a1pa's own run.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder a throwaway run takes for the user's home, inside its data folder: empty, never
/// the user's (`Paths::in_dir`).
pub const NO_HOME: &str = "no-home";

/// Where a1pa keeps things.
// Clone: each front end and the engine's tasks keep their own copy (a few paths, once).
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    home: Home,
}

/// The user's home folder, as a run of a1pa reaches it.
// Clone: with its `Paths`.
#[derive(Clone, Debug)]
enum Home {
    /// The user's own: a1pa's run on their data.
    Real,
    /// A folder of a throwaway run's own (a test, a capture, a scripted run): nothing it does
    /// reaches the user's CLIs.
    Kept(PathBuf),
}

impl Paths {
    /// `A1PA_DATA` (a throwaway folder for demos and screenshots) holds everything, the home
    /// folder too (`in_dir`); else the platform's folders and the user's own home.
    pub fn detect() -> Paths {
        if let Ok(dir) = std::env::var("A1PA_DATA")
            && !dir.is_empty()
        {
            return Paths::in_dir(Path::new(&dir));
        }
        match directories::ProjectDirs::from("", "", "a1pa") {
            Some(d) => Paths {
                config: d.config_dir().join("config.toml"),
                data: d.data_dir().to_path_buf(),
                home: Home::Real,
            },
            None => Paths {
                config: PathBuf::from("a1pa/config.toml"),
                data: PathBuf::from("a1pa/data"),
                home: Home::Real,
            },
        }
    }

    /// Everything in `root`, a throwaway folder (a test, a capture, a scripted run): its home
    /// folder too, `data/no-home`, so that no CLI folder of the user's is ever read or written.
    pub fn in_dir(root: &Path) -> Paths {
        // Its long form: the data folder is compared with what git says of its copies.
        let root = crate::long_path::long(root);
        let data = root.join("data");
        Paths {
            config: root.join("config.toml"),
            home: Home::Kept(data.join(NO_HOME)),
            data,
        }
    }

    /// The user's home folder as this run reaches it, where each CLI keeps its own folder; None:
    /// the system tells none.
    pub fn home(&self) -> Option<PathBuf> {
        match &self.home {
            Home::Real => real_home(),
            // Owned: the caller joins a CLI's folder to it.
            Home::Kept(dir) => Some(dir.clone()),
        }
    }

    /// Whether this run reaches the user's own home and CLIs.
    pub fn real_home(&self) -> bool {
        matches!(self.home, Home::Real)
    }

    /// A CLI's own variable naming its folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`), for the user's
    /// real home only: a throwaway run never follows it to the user's folders.
    pub fn cli_var(&self, name: &str) -> Option<PathBuf> {
        if !self.real_home() {
            return None;
        }
        alpaa_connectors::env_var(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }

    pub fn conversations(&self) -> PathBuf {
        self.data.join("conversations")
    }

    pub fn accounts(&self) -> PathBuf {
        self.data.join("accounts")
    }

    pub fn usage(&self) -> PathBuf {
        self.data.join("usage.json")
    }
}

/// The user's real home folder. A test binary that gets here fails at once and says why: a test
/// reaches the CLIs through a home of its own (`Paths::in_dir`), never the user's.
fn real_home() -> Option<PathBuf> {
    assert!(
        !test_binary(),
        "a test reached the user's real home folder (their ~/.claude, ~/.codex, ~/.gemini): \
         build its engine on Paths::in_dir"
    );
    // Found once: the user's home does not move while a1pa runs, and a card asks for each
    // account's folder at each change.
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(|| directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()))
        .clone()
}

/// Whether this process is a test binary, as cargo builds one: `deps/<crate>-<16 hex digits>`.
fn test_binary() -> bool {
    static TEST: OnceLock<bool> = OnceLock::new();
    *TEST.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let in_deps = exe
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d == "deps");
        let hashed = exe
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once('-'))
            .is_some_and(|(_, h)| h.len() == 16 && h.chars().all(|c| c.is_ascii_hexdigit()));
        in_deps && hashed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test that reaches for the user's real home folder fails at once, saying why; one built
    /// on a throwaway folder gets a home of its own inside it.
    #[test]
    #[should_panic(expected = "real home folder")]
    fn a_test_never_reaches_the_users_home() {
        let throwaway = Paths::in_dir(Path::new("root"));
        assert_eq!(
            throwaway.home(),
            Some(Path::new("root").join("data").join(NO_HOME))
        );
        assert!(!throwaway.real_home() && throwaway.cli_var("PATH").is_none());
        let users = Paths {
            config: PathBuf::from("config.toml"),
            data: PathBuf::from("data"),
            home: Home::Real,
        };
        let _ = users.home();
    }
}
