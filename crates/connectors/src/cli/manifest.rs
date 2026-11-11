//! Which versions of the account CLIs a1pa cannot work with, kept in a file of the app
//! (`manifest.json`, no network: a new list comes with a new build), and how the copy found on
//! the machine updates, by the manager that installed it (the commands their makers document:
//! code.claude.com/docs/en/setup and the Codex README, read 2026-11-08). A broken version shows
//! one sentence and "Update" where the connector is (docs/CONNECTORS.md §1.2).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use super::output;

/// The list, as built in. Empty until a version is known to fail: nothing is guessed.
const BUILT_IN: &str = include_str!("manifest.json");

/// A CLI version, as `x.y.z` (a tag: copied freely).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// The first `x.y.z` in a `--version` line: "2.1.319 (Claude Code)", "codex-cli 0.166.0".
    pub fn parse(line: &str) -> Option<Version> {
        line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .find_map(|word| {
                let mut parts = word.split('.').map(|p| p.parse::<u32>().ok());
                match (parts.next(), parts.next(), parts.next(), parts.next()) {
                    (Some(Some(a)), Some(Some(b)), Some(Some(c)), None) => Some(Version(a, b, c)),
                    _ => None,
                }
            })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The account CLIs a1pa runs (a tag: copied freely).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    ClaudeCode,
    Codex,
}

/// The versions known broken, by CLI: inclusive ranges, `[from, to]`.
#[derive(Debug, Default, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    claude: Vec<(String, String)>,
    #[serde(default)]
    codex: Vec<(String, String)>,
}

impl Manifest {
    /// The built-in list, or the one at `path` (a broken version simulated, for a test or a
    /// capture); the built-in one if that file can't be read.
    pub fn load(path: Option<&Path>) -> Manifest {
        let read = path.and_then(|p| std::fs::read_to_string(p).ok());
        let text = read.as_deref().unwrap_or(BUILT_IN);
        serde_json::from_str(text).unwrap_or_else(|e| {
            tracing::error!("the CLI manifest can't be read: {e}");
            Manifest::default()
        })
    }

    /// Whether `cli` at `version` is known not to work with a1pa.
    pub fn broken(&self, cli: Cli, version: Version) -> bool {
        let ranges = match cli {
            Cli::ClaudeCode => &self.claude,
            Cli::Codex => &self.codex,
        };
        ranges.iter().any(
            |(from, to)| match (Version::parse(from), Version::parse(to)) {
                (Some(from), Some(to)) => (from..=to).contains(&version),
                _ => false,
            },
        )
    }
}

/// How a CLI found on the machine updates: the program and its arguments, as the manager that
/// installed it documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Update {
    /// As typed in a terminal, for the user to read (made once per check, kept by the view).
    pub fn line(&self) -> String {
        let name = self
            .program
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        std::iter::once(name)
            .chain(self.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The update of `cli` installed at `bin`, by its manager; None when that manager needs more
/// than a click (a system package manager asks for an administrator) or is not known.
pub fn update_of(cli: Cli, bin: &Path) -> Option<Update> {
    // Links resolved: Homebrew's and WinGet's commands are links into their own folders. One
    // owned path, its separators made one, read once per check.
    let real = std::fs::canonicalize(bin).unwrap_or_else(|_| bin.to_path_buf());
    let path = real.to_string_lossy().replace('\\', "/");
    let has = |part: &str| path.split('/').any(|p| p.eq_ignore_ascii_case(part));
    let package = match cli {
        Cli::ClaudeCode => "@anthropic-ai/claude-code@latest",
        Cli::Codex => "@openai/codex@latest",
    };
    let npm_shim = bin.parent().is_some_and(|dir| {
        dir.join("node_modules").is_dir() || dir.join("../lib/node_modules").is_dir()
    });
    // Owned: the update outlives the check that found it (the connector's view keeps it).
    let update = |program: &str, args: &[&str]| Update {
        program: PathBuf::from(program),
        args: args.iter().map(|a| a.to_string()).collect(),
    };
    if has("node_modules") || npm_shim {
        let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
        // The npm of the node that holds the CLI: beside the shim, or in the `bin` beside
        // `lib/node_modules` (an app opened from the Finder has no Homebrew or nvm in its PATH).
        let beside = bin.parent().map(|d| d.join(npm));
        let prefix = above(&real, "node_modules").map(|dir| {
            if dir.file_name().is_some_and(|n| n == "lib") {
                dir.with_file_name("bin").join(npm)
            } else {
                dir.join(npm)
            }
        });
        let program = found(beside.into_iter().chain(prefix), npm);
        return Some(Update {
            program,
            ..update(npm, &["install", "-g", package])
        });
    }
    if has("Caskroom") || has("Cellar") || path.contains("/homebrew/") || has("linuxbrew") {
        // The cask is the folder under Caskroom (`claude-code@latest` tracks the latest).
        let cask = path
            .split('/')
            .skip_while(|p| *p != "Caskroom")
            .nth(1)
            .map(str::to_string)
            .unwrap_or_else(|| match cli {
                Cli::ClaudeCode => "claude-code".to_string(),
                Cli::Codex => "codex".to_string(),
            });
        // Homebrew's own `brew`, beside its Caskroom or Cellar, as the PATH may not hold it.
        let prefix = above(&real, "Caskroom").or_else(|| above(&real, "Cellar"));
        let program = found(prefix.map(|p| p.join("bin").join("brew")), "brew");
        return Some(Update {
            program,
            ..update("brew", &["upgrade", &cask])
        });
    }
    if has("WinGet") {
        return match cli {
            Cli::ClaudeCode => Some(update(
                "winget",
                &[
                    "upgrade",
                    "Anthropic.ClaudeCode",
                    "--accept-source-agreements",
                    "--accept-package-agreements",
                ],
            )),
            Cli::Codex => None,
        };
    }
    let native = path.contains("/.local/bin/") || path.contains("/.local/share/claude/");
    match cli {
        Cli::ClaudeCode if native => Some(Update {
            program: bin.to_path_buf(),
            args: vec!["update".to_string()],
        }),
        _ => None,
    }
}

/// The folder holding the nearest folder named `name` above `path`.
fn above(path: &Path, name: &str) -> Option<PathBuf> {
    let dir = path
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == name))?;
    // Owned: the update keeps the program found under it.
    dir.parent().map(Path::to_path_buf)
}

/// The first of `places` that is a file, else `name` for the PATH to find.
fn found(places: impl IntoIterator<Item = PathBuf>, name: &str) -> PathBuf {
    places
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// The version of the CLI at `bin`, from its `--version` (no session, no network); None if it
/// does not answer one. In the user's environment: an npm shim finds its `node` on the PATH.
pub async fn version(bin: &Path) -> Option<Version> {
    // Copied once per check: the child takes its own environment.
    let env = crate::platform::vars_os();
    let (_, stdout, _) = output(bin, &["--version"], env, Duration::from_secs(10))
        .await
        .ok()?;
    Version::parse(&stdout)
}

/// Runs `update` in the user's environment (its PATH finds npm, Homebrew, WinGet), ten minutes
/// at most; Err: its last words.
pub async fn run(update: &Update) -> Result<(), String> {
    // Borrowed views of the arguments, and the user's environment copied once per update.
    let args: Vec<&str> = update.args.iter().map(String::as_str).collect();
    let env = crate::platform::vars_os();
    match output(&update.program, &args, env, Duration::from_secs(600)).await {
        Ok((Some(0), _, _)) => Ok(()),
        Ok((_, out, err)) => Err(last_words(&err)
            .or_else(|| last_words(&out))
            .unwrap_or_else(|| format!("{} failed", update.line()))),
        Err(e) => Err(e.to_string()),
    }
}

/// A command's last line that says something.
fn last_words(text: &str) -> Option<String> {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_read_from_what_each_cli_prints() {
        assert_eq!(
            Version::parse("2.1.319 (Claude Code)"),
            Some(Version(2, 1, 319))
        );
        assert_eq!(
            Version::parse("codex-cli 0.166.0"),
            Some(Version(0, 166, 0))
        );
        assert_eq!(Version::parse("no version here"), None);
    }

    #[test]
    fn a_version_in_a_broken_range_is_broken() {
        let m: Manifest = serde_json::from_str(r#"{"claude":[["2.0.0","2.0.9"]]}"#).unwrap();
        assert!(m.broken(Cli::ClaudeCode, Version(2, 0, 3)));
        assert!(!m.broken(Cli::ClaudeCode, Version(2, 1, 0)));
        assert!(!m.broken(Cli::Codex, Version(2, 0, 3)));
    }

    #[test]
    fn each_manager_updates_its_own_copy() {
        let line = |cli, p: &str| update_of(cli, Path::new(p)).map(|u| u.line());
        assert_eq!(
            line(Cli::ClaudeCode, "/home/u/.local/bin/claude").as_deref(),
            Some("claude update")
        );
        assert_eq!(
            line(
                Cli::ClaudeCode,
                "/opt/homebrew/Caskroom/claude-code@latest/2.1.3/claude"
            )
            .as_deref(),
            Some("brew upgrade claude-code@latest")
        );
        assert_eq!(
            line(
                Cli::Codex,
                "/usr/lib/node_modules/@openai/codex/vendor/x/bin/codex"
            )
            .as_deref(),
            Some("npm install -g @openai/codex@latest")
        );
        assert_eq!(
            line(
                Cli::ClaudeCode,
                "C:/Users/u/AppData/Local/Microsoft/WinGet/Packages/Anthropic.ClaudeCode/claude.exe"
            )
            .as_deref(),
            Some(
                "winget upgrade Anthropic.ClaudeCode --accept-source-agreements --accept-package-agreements"
            )
        );
        // A system package manager asks for an administrator: no click updates it.
        assert_eq!(line(Cli::ClaudeCode, "/usr/bin/claude"), None);
    }

    /// The manager beside the CLI runs it, whatever the app's PATH holds (an app opened from
    /// the Finder has no Homebrew in it).
    #[test]
    fn the_manager_beside_the_cli_is_the_one_run() {
        let root = std::env::temp_dir().join(format!("a1pa-manager-{}", std::process::id()));
        let cli = root.join("Caskroom/claude-code/2.1.3/claude");
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, "").unwrap();
        let brew = root.join("bin/brew");
        std::fs::create_dir_all(brew.parent().unwrap()).unwrap();
        std::fs::write(&brew, "").unwrap();
        let update = update_of(Cli::ClaudeCode, &cli).unwrap();
        let same = std::fs::canonicalize(&update.program).ok() == std::fs::canonicalize(&brew).ok();
        let _ = std::fs::remove_dir_all(&root);
        assert!(same, "{:?}", update.program);
        assert_eq!(update.args, ["upgrade", "claude-code"]);
    }
}
