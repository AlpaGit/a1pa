//! The settings file and the data folder: where they are, and the folders and files inside.

use std::path::{Path, PathBuf};

/// Where a1pa keeps things.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl Paths {
    /// `A1PA_DATA` (a throwaway folder for demos and screenshots) holds everything; else the
    /// platform's folders.
    pub fn detect() -> Paths {
        if let Ok(dir) = std::env::var("A1PA_DATA")
            && !dir.is_empty()
        {
            let root = PathBuf::from(dir);
            return Paths {
                config: root.join("config.toml"),
                data: root.join("data"),
            };
        }
        match directories::ProjectDirs::from("", "", "a1pa") {
            Some(d) => Paths {
                config: d.config_dir().join("config.toml"),
                data: d.data_dir().to_path_buf(),
            },
            None => Paths {
                config: PathBuf::from("a1pa/config.toml"),
                data: PathBuf::from("a1pa/data"),
            },
        }
    }

    pub fn in_dir(root: &Path) -> Paths {
        Paths {
            config: root.join("config.toml"),
            data: root.join("data"),
        }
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
