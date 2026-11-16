//! The hook of the user's that said no, as git's own trace tells it (`GIT_TRACE2_EVENT`): a
//! child of git's of class `hook` that exited with another code than 0. Git's words are
//! translated where git is (Linux, macOS), and a repository may hold hook files git never ran
//! for this command (husky writes one for each hook): its trace is neither.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::live::{Live, run_halting};
use crate::run::{GitError, Mode, command};
use crate::stop::Halt;

/// What names the trace files, in the repository's git folder (never in its working tree).
pub(crate) const TRACE: &str = "a1pa-trace2-";

/// How old a trace file left by a run cut short (a1pa closed mid-push) is before it goes.
const LEFT_FOR: Duration = Duration::from_secs(60 * 60);

/// Each traced run's file, numbered within the process.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The hooks that can stop what git does: only their no is a refusal (a `post-checkout` that
/// fails, git-lfs's missing, stops nothing).
const STOPPING: [&str; 9] = [
    "pre-push",
    "reference-transaction",
    "pre-merge-commit",
    "pre-rebase",
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "pre-applypatch",
    "applypatch-msg",
];

/// How a traced run ends.
pub(crate) enum How<'a> {
    /// To its end whatever becomes of a1pa (`settled`): an integration, its going on, which a
    /// kill would leave halfway, its index locked.
    Settled,
    /// Settled, with this command's own reflog action proving its completed reference move.
    SettledAs(&'a str),
    /// Ended with its run when it is dropped (a1pa closing), or as soon as `halt` says so (the
    /// user's Stop), and the locks it left then taken away: a push, which reaches the remote.
    Halting(Halt<'a>),
}

/// Runs `git -C root args…` for `mode`, each line told as it comes, with git's trace written to a
/// file of the git folder `git_dir`, read once it ends, then gone: a failure that a hook made is
/// `GitError::Hook` with git's words, whatever their language; any other, git's words. It ends
/// as `how` says.
pub(crate) async fn traced(
    root: &Path,
    git_dir: &Path,
    args: &[&str],
    limit: Duration,
    mode: Mode,
    live: Live<'_>,
    how: How<'_>,
) -> Result<String, GitError> {
    // Allocated: the trace's path, once a run (git wants it whole). The moment in it: a file a
    // run cut short left under the same process number (reused) is never this run's.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let trace = Trace(git_dir.join(format!(
        "{TRACE}{}-{}-{now}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    // Empty to begin with: git appends to what it finds.
    let _ = std::fs::write(&trace.0, b"");
    let mut cmd = command(root, args, mode);
    // The run is a session of its own (a1pa started from a hook would nest it in another's).
    cmd.env("GIT_TRACE2_EVENT", &trace.0)
        .env_remove("GIT_TRACE2_PARENT_SID");
    if let How::SettledAs(action) = &how {
        cmd.env("GIT_REFLOG_ACTION", *action);
    }
    let went = match how {
        How::Settled | How::SettledAs(_) => {
            crate::settled::run_settled(cmd, git_dir, None, limit, live).await
        }
        How::Halting(halt) => {
            let started = std::time::SystemTime::now();
            let went = run_halting(cmd, limit, live, Some(halt)).await;
            if went == Err(GitError::Stopped) {
                crate::stop::clear_locks(git_dir, started);
            }
            went
        }
    };
    let said = std::fs::read_to_string(&trace.0).ok();
    drop(trace);
    match went {
        Err(GitError::Failed(words)) => match said.as_deref().and_then(failed_hook) {
            Some(hook) => Err(GitError::hook(hook, words)),
            None => Err(GitError::Failed(words)),
        },
        other => other,
    }
}

/// A trace file, gone with its run, even one dropped halfway (a stop); one that does not go (a1pa
/// closed meanwhile, the file held a moment) is taken by `sweep`, an hour later.
struct Trace(std::path::PathBuf);

impl Drop for Trace {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Takes away the trace files a run cut short left in the git folder `git_dir` (a1pa closed
/// while git ran), once they are an hour old: a run at work in another a1pa never loses its own.
pub(crate) fn sweep(git_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(git_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > LEFT_FOR);
        let name = entry.file_name();
        let ours = [TRACE, crate::settled::RUN]
            .iter()
            .any(|p| name.to_string_lossy().starts_with(p));
        if old && ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The hook that said no, from git's trace (one JSON event a line): one of those that can stop
/// what git does (`STOPPING`), run by the git a1pa ran, else by a git it ran itself (a rebase
/// commits through a `git commit` of its own, whose session nests under its own).
fn failed_hook(trace: &str) -> Option<&str> {
    let mut top: Option<&str> = None;
    // Borrowed from the trace: each stopping hook started (its session, its child's number, its
    // name), and the first that failed in a nested session.
    let mut hooks: Vec<(&str, &str, &str)> = Vec::new();
    let mut nested = None;
    for line in trace.lines() {
        let Some(sid) = field(line, "sid") else {
            continue;
        };
        // The first event is the git a1pa ran: its children are named after it.
        let own = *top.get_or_insert(sid) == sid;
        match field(line, "event") {
            Some("child_start") if field(line, "child_class") == Some("hook") => {
                // A `reference-transaction`'s no once the references moved (`committed`,
                // `aborted`) changes nothing; in any other state (`prepared`) it stops git.
                let ignored = |name: &str| {
                    name == "reference-transaction"
                        && ["\"committed\"]", "\"aborted\"]"]
                            .iter()
                            .any(|state| line.contains(state))
                };
                if let (Some(id), Some(name)) = (field(line, "child_id"), field(line, "hook_name"))
                    && STOPPING.contains(&name)
                    && !ignored(name)
                {
                    hooks.push((sid, id, name));
                }
            }
            Some("child_exit") if field(line, "code").is_some_and(|c| c != "0") => {
                let id = field(line, "child_id");
                let Some((_, _, name)) = hooks.iter().find(|(s, h, _)| *s == sid && Some(*h) == id)
                else {
                    continue;
                };
                if own {
                    return Some(name);
                }
                nested.get_or_insert(*name);
            }
            _ => {}
        }
    }
    nested
}

/// The value of `key` in one of git's JSON events: a string's (git's names hold no escapes) or
/// a number's, as written.
fn field<'l>(line: &'l str, key: &str) -> Option<&'l str> {
    // The key quoted and followed by a colon, found without a copy of it.
    let at = line.match_indices(key).find_map(|(at, _)| {
        let end = at + key.len();
        (line[..at].ends_with('"') && line[end..].starts_with("\":")).then_some(end + 2)
    })?;
    let rest = &line[at..];
    match rest.strip_prefix('"') {
        Some(text) => text.split('"').next(),
        None => rest.split([',', '}']).next().map(str::trim),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trace as git 2.45 writes it for a push its pre-push hook refused, the hook running a git
    /// of its own: the hook is named by git's events, not by the nested git's (which ran no hook
    /// that failed), nor by the transport that exited fine.
    #[test]
    fn the_hook_that_said_no_is_read_in_gits_trace() {
        let top = "20261113T194456.308838Z-Hf90ced91-P0000efb4";
        let nested = format!("{top}/20261113T194456.560113Z-Hf90ced91-P0000a62c");
        let trace = [
            format!("{{\"event\":\"version\",\"sid\":\"{top}\",\"thread\":\"main\"}}"),
            format!(
                "{{\"event\":\"child_start\",\"sid\":\"{top}\",\"child_id\":0,\
                 \"child_class\":\"transport/file\",\"argv\":[\"git-receive-pack\"]}}"
            ),
            format!(
                "{{\"event\":\"child_start\",\"sid\":\"{top}\",\"child_id\":1,\
                 \"child_class\":\"hook\",\"hook_name\":\"pre-push\",\"use_shell\":false,\
                 \"argv\":[\".git/hooks/pre-push\",\"origin\"]}}"
            ),
            format!(
                "{{\"event\":\"child_start\",\"sid\":\"{nested}\",\"child_id\":0,\
                 \"child_class\":\"hook\",\"hook_name\":\"post-checkout\"}}"
            ),
            format!("{{\"event\":\"child_exit\",\"sid\":\"{nested}\",\"child_id\":0,\"code\":3}}"),
            format!(
                "{{\"event\":\"child_exit\",\"sid\":\"{top}\",\"child_id\":1,\"pid\":55864,\
                 \"code\":1,\"t_rel\":0.467401}}"
            ),
            format!("{{\"event\":\"child_exit\",\"sid\":\"{top}\",\"child_id\":0,\"code\":0}}"),
        ]
        .join("\n");
        assert_eq!(failed_hook(&trace), Some("pre-push"));
        // A hook that let it through, and a failure of git's own: no hook to name.
        let fine = trace.replace("\"code\":1,", "\"code\":0,");
        assert_eq!(failed_hook(&fine), None);
        // A hook that stops nothing (a post-checkout that failed) is no refusal; a commit's hook
        // that failed in a git the command ran (a rebase's commit) is one.
        let nested_commit = fine.replace(
            "\"hook_name\":\"post-checkout\"",
            "\"hook_name\":\"commit-msg\"",
        );
        assert_eq!(failed_hook(&nested_commit), Some("commit-msg"));
        let checkout = fine
            .replace(
                "\"hook_name\":\"pre-push\"",
                "\"hook_name\":\"post-checkout\"",
            )
            .replace(
                "\"child_id\":1,\"pid\":55864,\"code\":0,",
                "\"child_id\":1,\"pid\":55864,\"code\":2,",
            );
        assert_eq!(failed_hook(&checkout), None);
        // A reference-transaction's no stops git, unless the references moved already.
        let transaction = |state: &str| {
            fine.replace(
                "\"hook_name\":\"pre-push\",\"use_shell\":false,\
                 \"argv\":[\".git/hooks/pre-push\",\"origin\"]",
                &format!(
                    "\"hook_name\":\"reference-transaction\",\"use_shell\":false,\
                     \"argv\":[\".git/hooks/reference-transaction\",\"{state}\"]"
                ),
            )
            .replace(
                "\"child_id\":1,\"pid\":55864,\"code\":0,",
                "\"child_id\":1,\"pid\":55864,\"code\":1,",
            )
        };
        assert_eq!(failed_hook(&transaction("committed")), None);
        assert_eq!(
            failed_hook(&transaction("prepared")),
            Some("reference-transaction")
        );
    }
}
