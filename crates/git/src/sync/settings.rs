//! What the repository's settings say of a sync of its branch.

use std::path::Path;

use crate::LOCAL;
use crate::run::git;

/// What the repository's settings say of a sync of its branch, read in one go (a git process
/// costs tens of milliseconds): where the branch is pushed, how it integrates, whether the user
/// has an SSH command of their own, whether commits are signed.
#[derive(Default)]
pub(crate) struct Settings {
    /// `branch.<name>.remote` and `.merge` (empty when unset).
    pub(crate) remote: String,
    pub(crate) merge: String,
    /// `branch.<name>.rebase`, else `pull.rebase`; `pull.ff`.
    pub(super) rebase: String,
    pub(super) ff: String,
    /// A push remote of the user's own (`branch.<name>.pushRemote`, `remote.pushDefault`, their
    /// values kept for a first push), refspecs of a remote's own (`remote.<r>.push`).
    pub(super) push_own: bool,
    pub(super) push_remote: Option<String>,
    pub(super) push_default: Option<String>,
    pub(super) push_spec: bool,
    pub(crate) own_ssh: bool,
    /// The remotes set, by name, in the settings' order.
    pub(crate) remotes: Vec<String>,
    pub(super) signs: bool,
}

/// The keys `Settings` reads, as `git config --get-regexp` matches them (in lower case).
const SETTINGS: &str = r"^(branch\..*\.(remote|merge|rebase|pushremote)|pull\.(rebase|ff)|remote\.pushdefault|remote\..*\.(push|url)|core\.sshcommand|commit\.gpgsign)$";

impl Settings {
    /// Whether a push of branch `name` goes to the branch it follows: its own name there, on the
    /// remote it follows, no push setup of the user's sending it elsewhere.
    pub(crate) fn pushes_to_upstream(&self, name: &str) -> bool {
        !self.push_own
            && !self.push_spec
            && !self.remote.is_empty()
            && self.merge.strip_prefix("refs/heads/") == Some(name)
    }

    pub(crate) async fn read(root: &Path, name: &str) -> Settings {
        Settings::of(&Settings::raw(root).await, name)
    }

    /// The settings' lines as git writes them, read by one git process (none read: none set).
    pub(crate) async fn raw(root: &Path) -> String {
        git(root, &["config", "--get-regexp", SETTINGS], LOCAL)
            .await
            .unwrap_or_default()
    }

    /// The remote a branch with none of its own goes to: `origin`, else the first one set.
    pub(crate) fn first_remote(&self) -> Option<&str> {
        self.remotes
            .iter()
            .find(|r| *r == "origin")
            .or(self.remotes.first())
            .map(String::as_str)
    }

    /// The settings of branch `name`, from their lines (`raw`).
    pub(crate) fn of(out: &str, name: &str) -> Settings {
        // Allocated: the branch's keys, once a sync (git writes section and key in lower case,
        // the branch's name as it is).
        let own = format!("branch.{name}.");
        let mut set = Settings::default();
        let mut pull_rebase = String::new();
        for line in out.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            // Owned: each value outlives git's output.
            let value = value.trim().to_string();
            match key.strip_prefix(own.as_str()) {
                Some("remote") => set.remote = value,
                Some("merge") => set.merge = value,
                Some("rebase") => set.rebase = value,
                Some("pushremote") => {
                    set.push_own = true;
                    set.push_remote = Some(value);
                }
                _ => match key {
                    "pull.rebase" => pull_rebase = value,
                    "pull.ff" => set.ff = value,
                    "remote.pushdefault" => {
                        set.push_own = true;
                        set.push_default = Some(value);
                    }
                    "core.sshcommand" => set.own_ssh = true,
                    "commit.gpgsign" => {
                        set.signs = matches!(value.as_str(), "true" | "yes" | "on" | "1");
                    }
                    k if k.starts_with("remote.") && k.ends_with(".push") => set.push_spec = true,
                    k => {
                        // A remote, by its name (as it is written): owned past git's output.
                        if let Some(remote) = k
                            .strip_prefix("remote.")
                            .and_then(|r| r.strip_suffix(".url"))
                        {
                            set.remotes.push(remote.to_string());
                        }
                    }
                },
            }
        }
        if set.rebase.is_empty() {
            set.rebase = pull_rebase;
        }
        set.own_ssh |=
            std::env::var_os("GIT_SSH_COMMAND").is_some() || std::env::var_os("GIT_SSH").is_some();
        set
    }
}
