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
    /// values kept for a first push), and the refspecs of each remote that has its own
    /// (`remote.<r>.push`: the remote, the refspec, in the settings' order).
    pub(super) push_own: bool,
    pub(super) push_remote: Option<String>,
    pub(super) push_default: Option<String>,
    pub(super) push_specs: Vec<(String, String)>,
    /// Where each remote's fetched references are kept locally, in configuration order.
    pub(super) fetch_specs: Vec<(String, String)>,
    pub(crate) own_ssh: bool,
    /// The remotes set, by name, in the settings' order.
    pub(crate) remotes: Vec<String>,
    pub(super) signs: bool,
}

/// The keys `Settings` reads, as `git config --get-regexp` matches them (in lower case).
const SETTINGS: &str = r"^(branch\..*\.(remote|merge|rebase|pushremote)|pull\.(rebase|ff)|remote\.pushdefault|remote\..*\.(push|fetch|url)|core\.sshcommand|commit\.gpgsign)$";

/// Where the refspecs of a remote send a branch when git pushes to it with none named.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Sent {
    /// The remote has no refspecs of its own: a sync pushes the branch alone, to its own name.
    Alone,
    /// To these references of the remote, in the settings' order (`refs/heads/main`,
    /// `refs/for/main`): every refspec that names the branch, and the first pattern that takes it.
    To(Vec<String>),
    /// Only `:`, the branches of the same name: this one only if the remote has it already.
    Matching,
    /// Its refspecs push other things, not this branch.
    Nowhere,
}

impl Sent {
    /// Whether it goes to `branch` of the remote, the branch's own name there (`refs/heads/main`),
    /// where the remote has it.
    pub(super) fn reaches(&self, branch: &str) -> bool {
        match self {
            Sent::Alone | Sent::Matching => true,
            Sent::To(dest) => dest.iter().any(|d| d == branch),
            Sent::Nowhere => false,
        }
    }
}

impl Settings {
    /// The local reference a fetch of `remote` updates for `reference`, according to its
    /// refspecs. Its branch need not exist yet; excluded or untracked references have none.
    pub(super) fn tracking(&self, remote: &str, reference: &str) -> Option<String> {
        let specs = || self.fetch_specs.iter().filter(|(r, _)| r == remote);
        let matched = |pattern: &str| match pattern.split_once('*') {
            Some((head, tail)) => reference.strip_prefix(head)?.strip_suffix(tail),
            None => (pattern == reference).then_some(""),
        };
        if specs().any(|(_, s)| s.strip_prefix('^').and_then(matched).is_some()) {
            return None;
        }
        specs().find_map(|(_, spec)| {
            let spec = spec.strip_prefix('+').unwrap_or(spec);
            let (from, to) = spec.split_once(':')?;
            let middle = matched(from)?;
            if to.is_empty() {
                return None;
            }
            // Owned: the destination outlives the settings and is kept for a stopped push.
            Some(match from.contains('*') {
                true => to.replacen('*', middle, 1),
                false => to.to_string(),
            })
        })
    }

    /// Whether a push of branch `name` goes to the branch it follows: its own name there, on the
    /// remote it follows, whatever the user's push setup says on the way (a push remote that is
    /// the one it follows, refspecs that keep its name).
    pub(crate) fn pushes_to_upstream(&self, name: &str) -> bool {
        !self.remote.is_empty()
            && self.merge.strip_prefix("refs/heads/") == Some(name)
            && self.push_remote_for(&self.remote) == self.remote
            && self.sent(&self.remote, name).reaches(&self.merge)
    }

    /// The remote a push of the branch goes to: the user's own (`pushRemote`, then
    /// `pushDefault`), else `follows`, the one it follows.
    pub(super) fn push_remote_for<'a>(&'a self, follows: &'a str) -> &'a str {
        self.push_remote
            .as_deref()
            .or(self.push_default.as_deref())
            .unwrap_or(follows)
    }

    /// Where the refspecs of `remote` send branch `name`, as git reads them for a push with none
    /// named: every refspec that names it (`HEAD`, its name), and the first pattern that takes it,
    /// each destination made whole (`main` is `refs/heads/main`); `:` alone, the branches the
    /// remote has of the same name; a refspec that leaves it out (`^refs/heads/wip*`) keeps it
    /// from the patterns and from `:`.
    pub(super) fn sent(&self, remote: &str, name: &str) -> Sent {
        let specs = || {
            self.push_specs
                .iter()
                .filter(move |(r, _)| r == remote)
                .map(|(_, s)| s.strip_prefix('+').unwrap_or(s))
        };
        if specs().next().is_none() {
            return Sent::Alone;
        }
        // Allocated: the branch's full name, once.
        let full = format!("refs/heads/{name}");
        // A pattern takes the full name (`refs/heads/*`, `refs/*`): what its star stands for.
        let pattern_takes = |from: &str| {
            let (head, tail) = from.split_once('*')?;
            full.strip_prefix(head)?.strip_suffix(tail)
        };
        // A name takes it as git reads a short one: `HEAD`, `main`, `heads/main`, in full.
        let names = |from: &str| {
            from == "HEAD"
                || from == name
                || from == full
                || from.strip_prefix("heads/") == Some(name)
        };
        // A refspec that leaves the branch out keeps it from the patterns and from `:`, never
        // from a refspec that names it.
        let left_out =
            specs()
                .filter_map(|s| s.strip_prefix('^'))
                .any(|out| match out.contains('*') {
                    true => pattern_takes(out).is_some(),
                    false => names(out),
                });
        // Allocated: each destination whole, a few.
        let whole = |r: &str| match r.starts_with("refs/") {
            true => r.to_string(),
            false => format!("refs/heads/{}", r.strip_prefix("heads/").unwrap_or(r)),
        };
        let (mut to, mut pattern, mut matching) = (Vec::new(), false, false);
        for spec in specs().filter(|s| !s.starts_with('^')) {
            if spec == ":" {
                matching = !left_out;
                continue;
            }
            let (from, dest) = spec.split_once(':').unwrap_or((spec, spec));
            if from.contains('*') {
                if pattern || left_out {
                    continue;
                }
                if let Some(middle) = pattern_takes(from) {
                    pattern = true;
                    to.push(whole(&dest.replacen('*', middle, 1)));
                }
            } else if names(from) {
                match dest == "HEAD" || dest == from {
                    true => to.push(whole(&full)),
                    false => to.push(whole(dest)),
                }
            }
        }
        match (to.is_empty(), matching) {
            (false, _) => Sent::To(to),
            (true, true) => Sent::Matching,
            (true, false) => Sent::Nowhere,
        }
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
                    k if k.starts_with("remote.") && k.ends_with(".fetch") => {
                        // Owned: a remote and its fetch mapping outlive git's output.
                        let remote = &k["remote.".len()..k.len() - ".fetch".len()];
                        set.fetch_specs.push((remote.to_string(), value));
                    }
                    k if k.starts_with("remote.") && k.ends_with(".push") => {
                        // Owned: the remote's name, past git's output (its refspec is `value`).
                        let remote = &k["remote.".len()..k.len() - ".push".len()];
                        set.push_specs.push((remote.to_string(), value));
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A push goes to the branch it follows whatever the user's setup says on the way there (a
    /// push remote that is the one it follows, refspecs that keep its name), and elsewhere only
    /// where that setup sends it elsewhere; a remote's refspecs say where a push to that remote
    /// goes, never to another.
    #[test]
    fn a_push_goes_where_the_users_setup_says() {
        let follows = "branch.main.remote origin\nbranch.main.merge refs/heads/main\n";
        let upstream = |extra: &str| Settings::of(&format!("{follows}{extra}"), "main");
        for there in [
            "",
            "remote.pushdefault origin\n",
            "branch.main.pushremote origin\n",
            "remote.origin.push HEAD\n",
            "remote.origin.push +refs/heads/*:refs/heads/*\n",
            "remote.origin.push :\n",
            "remote.review.push HEAD:refs/for/main\n",
            // Every refspec that names it goes: the review's, and the branch's own.
            "remote.origin.push HEAD:refs/for/main\nremote.origin.push refs/heads/*:refs/heads/*\n",
        ] {
            assert!(upstream(there).pushes_to_upstream("main"), "{there}");
        }
        for elsewhere in [
            "remote.pushdefault fork\n",
            "remote.origin.push HEAD:refs/for/main\n",
            "remote.origin.push refs/heads/other\n",
        ] {
            assert!(
                !upstream(elsewhere).pushes_to_upstream("main"),
                "{elsewhere}"
            );
        }
        let review =
            upstream("remote.origin.push ^refs/heads/wip\nremote.origin.push HEAD:refs/for/main\n");
        assert_eq!(
            review.sent("origin", "main"),
            Sent::To(vec!["refs/for/main".into()])
        );
        assert_eq!(review.sent("fork", "main"), Sent::Alone);
        assert_eq!(
            upstream("remote.origin.push refs/heads/other\n").sent("origin", "main"),
            Sent::Nowhere
        );
        let left_out = "remote.origin.push ^refs/heads/ma*\nremote.origin.push :\n";
        assert_eq!(upstream(left_out).sent("origin", "main"), Sent::Nowhere);
        // A refspec that names the branch goes all the same; a pattern takes its full name.
        let named_out =
            "remote.origin.push ^refs/heads/ma*\nremote.origin.push HEAD:refs/for/main\n";
        assert_eq!(
            upstream(named_out).sent("origin", "main"),
            Sent::To(vec!["refs/for/main".into()])
        );
        assert!(upstream("remote.origin.push refs/*:refs/*\n").pushes_to_upstream("main"));
        assert_eq!(
            upstream("remote.origin.push :\n").sent("origin", "main"),
            Sent::Matching
        );
        let named = upstream("remote.origin.push main:release\n");
        assert_eq!(
            named.sent("origin", "main"),
            Sent::To(vec!["refs/heads/release".into()])
        );
        let mapped = Settings::of(
            "remote.origin.fetch +refs/heads/*:refs/custom/origin/*\n\
             remote.origin.fetch ^refs/heads/private/*\n\
             remote.fork.fetch refs/heads/main:refs/custom/fork/main\n",
            "main",
        );
        assert_eq!(
            mapped.tracking("origin", "refs/heads/main").as_deref(),
            Some("refs/custom/origin/main")
        );
        assert_eq!(
            mapped.tracking("fork", "refs/heads/main").as_deref(),
            Some("refs/custom/fork/main")
        );
        assert_eq!(mapped.tracking("origin", "refs/heads/private/work"), None);
    }
}
