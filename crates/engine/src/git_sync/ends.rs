//! How a sync that stopped is said: git's words read for what they ask (a sign-in, a delay), and
//! a hook's no sent back to the agent that can fix it.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::GitError;

use super::SyncSaid;
use crate::Inner;
use crate::conversations::Out;

/// The bytes of a hook's words sent back to the agent at most: its last ones (a linter's
/// summary ends its output).
const WORDS_MOST: usize = 8 * 1024;

/// What a sync that waits for a git still at work alone says: nothing, the line before stays
/// (`did_nothing`), and it is tried again a while later.
pub(super) fn waiting() -> SyncSaid {
    SyncSaid::Synced {
        integrated: false,
        pushed: false,
        published: false,
        resolved: 0,
        both: Vec::new(),
        kept: Vec::new(),
    }
}

/// Git's words for a sync that stopped, said: a remote out of reach that asks the user to sign
/// in, one only out of reach (tried again later: whatever git's words, in whatever language, a
/// fetch or a push that got no answer is a delay), or git's words.
pub(super) fn failure_said(e: GitError, words: &mut Option<String>) -> SyncSaid {
    // What a giving up held, not all back: its own line, which names the file.
    if let GitError::NotBack(file) = e {
        return SyncSaid::NotBack(file);
    }
    // Owned: git's words, or the error said in words, kept by the outcome.
    let (text, reach) = match e {
        GitError::Offline(w) => (w, true),
        GitError::NotPushed(why) => match *why {
            GitError::Failed(w) => (w, false),
            GitError::Offline(w) => (w, true),
            other => (other.to_string(), false),
        },
        GitError::Failed(w) => (w, false),
        // Git here past its time and ended (no remote in it: a fetch's or a push's is
        // `Offline`); one still at work alone is waited for, said nowhere (`waiting`).
        GitError::Timeout => (super::said::git_too_long().to_string(), false),
        other => (other.to_string(), false),
    };
    // What a credential helper, SSH or the server say of a sign-in, in lower case: SSH's words
    // and the HTTP codes are never translated, git's are matched in English and in French.
    const SIGN_IN: [&str; 8] = [
        "authentication failed",
        "authentification",
        "username",
        "password",
        "terminal prompts disabled",
        "publickey",
        "host key verification failed",
        "error: 401",
    ];
    let lower = text.to_lowercase();
    // Refused for want of rights: no sign-in mends it, git's words say it.
    let barred = lower.contains("error: 403");
    let said = if reach && !barred && SIGN_IN.iter().any(|w| lower.contains(w)) {
        SyncSaid::SignIn
    } else if reach && !barred {
        // Cloned: the line keeps git's words, and so does the detail.
        SyncSaid::Offline(text.clone())
    } else {
        // Cloned: as above.
        SyncSaid::Failed(text.clone())
    };
    *words = Some(text);
    said
}

/// Sends a hook's no back to the agent of the conversation whose commit the sync followed, or
/// else of the latest conversation at work in the repository, as a message to it: it fixes what
/// the hook says and commits, and the sync runs again after that commit. Only an agent that runs
/// commands gets it (a chat could not fix anything), in a conversation out of the trash. Answers
/// whether one got it.
pub(super) fn hook_back(
    inner: &Arc<Inner>,
    folder: &Path,
    by: Option<&str>,
    branch: &str,
    hook: &str,
    words: &str,
) -> bool {
    let codes = |id: &str| {
        let kept = inner
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| m.trashed.is_none());
        kept && inner.pick_of(id).is_some_and(|p| {
            inner
                .provider(&p.connector)
                .is_some_and(|prov| !prov.modes(&p.model).is_empty())
        })
    };
    let id = match by.filter(|id| codes(id)) {
        // Owned: the message goes to it past this borrow.
        Some(id) => Some(id.to_string()),
        None => {
            // Copied out of the list's lock: the conversations in the folder, newest first.
            let mut here: Vec<(i64, String)> = inner
                .convs
                .lock()
                .iter()
                .filter(|m| m.trashed.is_none() && m.folders.iter().any(|f| f == folder))
                .map(|m| (m.updated, m.id.clone()))
                .collect();
            here.sort_unstable_by_key(|h| std::cmp::Reverse(h.0));
            here.into_iter().map(|(_, id)| id).find(|id| codes(id))
        }
    };
    let Some(id) = id else { return false };
    let mut from = words.len().saturating_sub(WORDS_MOST);
    while !words.is_char_boundary(from) {
        from += 1;
    }
    // Allocated: the message, once.
    let text = format!(
        "a1pa could not finish syncing the branch `{branch}`: the `{hook}` hook said no. What it \
         wrote:\n\n```\n{}\n```\n\nFix what it reports and commit: a1pa syncs the branch again \
         after your commit.",
        &words[from..]
    );
    inner.send_or_queue(&id, Out::text(text), None, Vec::new(), Vec::new());
    true
}
