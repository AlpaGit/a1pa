//! A sync, from its fetch to its push: the rounds of `alpaa_git::sync`, its conflicts resolved
//! between them, a failure that leaves nothing halfway, a hook's no sent back to the agent.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::{GitError, Op, Probe, Progress, Synced};
use tokio_util::sync::CancellationToken;

use super::{SyncEnd, SyncSaid, Syncing, said_of};
use crate::conversations::Out;
use crate::git::GitUpdate;
use crate::resolve::Resolving;
use crate::{EngineEvent, Inner};

/// The bytes of a hook's words sent back to the agent at most: its last ones (a linter's
/// summary ends its output).
const WORDS_MOST: usize = 8 * 1024;

/// Syncs `folder`'s repository (its top `root`), for conversation `by` when one made the
/// commit. Noted under way all along (`Inner::sync_note`): cut short, it is taken up again.
pub(super) async fn run(
    inner: &Arc<Inner>,
    folder: &Path,
    root: &Path,
    by: Option<&str>,
) -> SyncEnd {
    let note = inner.sync_note(root);
    // One cut short: the reference it kept before its integration, which it may have left
    // halfway.
    let cut = inner.cut_short(root).filter(|k| !k.is_empty());
    let send = |s: Syncing| {
        let _ = inner.events.send(EngineEvent::Git {
            // Owned: each update names its folder (a small path).
            folder: folder.to_path_buf(),
            update: GitUpdate::Sync(s),
        });
    };
    let live = |p: Progress| {
        if let Progress::Phase(phase) = p {
            send(Syncing::Phase(phase));
        }
    };
    let stamp = crate::conversations::now_ms().max(0) as u64;
    let lock = inner.git.of(folder);
    // The panel's Stop of a resolution stops this one's too, once it resolves (registered then:
    // a resolution of the user's before it is never cut).
    let stop = CancellationToken::new();
    let mut at = None;
    let mut end = SyncEnd {
        said: SyncSaid::Undone,
        resolved: Vec::new(),
        pick: None,
        both: Vec::new(),
        words: None,
        before: alpaa_git::head_of(folder).await,
        undo: None,
        over: None,
        again: false,
        left: None,
    };
    let mut done = Synced::default();
    // Cut short halfway through its integration (conflicts, a merge settled but not committed):
    // its own operation taken back, what was written meanwhile kept (an operation of the user's
    // is theirs, left alone); then synced again from the start, where it knows its branch and
    // its remote again, unless the user turned it off meanwhile.
    if let Some(kept) = &cut {
        let _guard = lock.lock().await;
        if mid_operation(folder).await
            && let Err(e) = alpaa_git::take_back(folder, kept, &[]).await
        {
            // The user's operation (`MidOperation`), or git's refusal: left as it is.
            tracing::debug!("sync in {}: not taken back ({e})", folder.display());
        }
    }
    // Under way from here (noted after the taking back: cut short again before it, it is taken
    // up again).
    note_under_way(&note, "");
    if cut.is_some() && inner.sync_off(folder) {
        end.said = said_of(&done, 0, &[]);
        forget(&note);
        return end;
    }
    let mut conflicts = 0;
    let mut noted = done.kept.is_some();
    let failed = loop {
        let went = {
            let _guard = lock.lock().await;
            alpaa_git::sync(folder, stamp, &mut done, &live).await
        };
        // HEAD kept: noted with the sync, for its Undo once taken up again.
        if !noted && let Some(kept) = &done.kept {
            note_under_way(&note, kept);
            noted = true;
        }
        match went {
            Ok(()) => break None,
            Err(GitError::Conflicts) => {}
            Err(e) => break Some(Stop::Git(e)),
        }
        if at.is_none() {
            // A handle on the same token: the folder's map stops it, the resolution watches it.
            at = Some(inner.git.start_resolving(folder, stop.clone()));
        }
        let resolving = |r: Resolving| match r {
            Resolving::File { at, of, path, .. } => send(Syncing::Resolving { at, of, path }),
            Resolving::Continuing(_) => send(Syncing::Phase(alpaa_git::Phase::Committing)),
            _ => {}
        };
        // The remote's versions kept beside carry its name (`origin`): read by the round that
        // integrated (none only when an integration cut short could not be taken back: then
        // nothing is kept both ways).
        let remote = Some(done.remote.as_str()).filter(|r| !r.is_empty());
        let r = crate::resolve::resolve(inner, folder, by, remote, &stop, &resolving).await;
        conflicts += r.conflicts;
        end.resolved.extend(r.files);
        end.both.extend(r.both);
        // The model of the latest round that resolved any.
        if r.pick.is_some() {
            end.pick = r.pick;
        }
        if let Some(f) = r.failure {
            // An outage, or every model at its limit: only a delay, tried again later.
            end.again = matches!(
                f,
                crate::commit_msg::Failure::Down | crate::commit_msg::Failure::Limit(_)
            );
            break Some(Stop::Unsettled(super::said::failure_words(&f)));
        }
        if r.stopped {
            // Owned: the outcome keeps its words.
            break Some(Stop::Unsettled(super::said::why_stopped().into()));
        }
        if let Some((file, _)) = r.left.first() {
            break Some(Stop::Unsettled(
                super::said::why_left().replace("{file}", file),
            ));
        }
        match r.continued {
            // On to the push, or to the next commit a rebase stopped on.
            Some(Ok(())) => {}
            Some(Err(e)) if still_in_conflict(folder).await => {
                tracing::debug!("sync in {}: stopped again ({e})", folder.display());
            }
            Some(Err(GitError::Failed(words))) => {
                let hooks = alpaa_git::COMMIT_HOOKS;
                break Some(Stop::Git(
                    match alpaa_git::refusing_hook(folder, hooks).await {
                        Some(hook) => GitError::hook(hook, words),
                        None => GitError::Failed(words),
                    },
                ));
            }
            Some(Err(e)) => break Some(Stop::Git(e)),
            // Nothing a model could settle, nothing gone on.
            None => break Some(Stop::Unsettled(String::new())),
        }
    };
    if let Some(at) = at {
        inner.git.end_resolving(folder, at);
    }
    if failed.is_some()
        && let Some(kept) = &done.kept
    {
        // Nothing left halfway: an integration of its own stopped is given up, what was written
        // meanwhile kept (an agent's, the user's), what its models wrote aside.
        let _guard = lock.lock().await;
        // Borrowed: the files the models wrote, a few.
        let ours: Vec<&str> = end
            .resolved
            .iter()
            .map(String::as_str)
            .chain(end.both.iter().map(|(p, _)| p.as_str()))
            .collect();
        if mid_operation(folder).await
            && let Err(e) = alpaa_git::take_back(folder, kept, &ours).await
        {
            tracing::debug!("sync in {}: not taken back ({e})", folder.display());
        }
        done.head = alpaa_git::head_of(folder).await;
        // Back where HEAD was kept: nothing of it stays integrated, nothing to take back.
        if let Some(kept) = &done.kept
            && !done.pushed
            && alpaa_git::commit_of(folder, kept).await == done.head
        {
            done.integrated = false;
        }
    }
    end.said = match failed {
        None => said_of(&done, conflicts, &end.both),
        Some(Stop::Git(GitError::Hook(said))) => {
            let alpaa_git::HookSaid { hook, words } = *said;
            let sent = inner.hook_goes(root, &words)
                && hook_back(inner, folder, by, &done.branch, &hook, &words);
            if sent {
                inner.hook_sent(root, &words);
            }
            end.words = Some(words);
            SyncSaid::Hook { hook, sent }
        }
        Some(Stop::Unsettled(why)) => SyncSaid::Unsettled(why),
        Some(Stop::Git(e)) => failure_said(e, &mut end.words),
    };
    end.again |= matches!(end.said, SyncSaid::Offline(_));
    if done.held == Some(alpaa_git::Held::Rewritten) {
        // Taken: held before anything was pushed, its Undo has no use for it.
        end.over = done.was.take();
    }
    if let Some(head) = &done.head
        && !done.branch.is_empty()
    {
        // Cloned: the outcome keeps where HEAD was left, `done` goes to its Undo.
        end.left = Some((done.branch.clone(), head.as_str().into()));
    }
    // Shared: the panel's Undo and the palette's hold the same.
    end.undo = done
        .undoable()
        .then(|| Op::Unsync(Arc::new(std::mem::take(&mut done))));
    forget(&note);
    end
}

/// Nothing is left halfway now: no longer under way.
fn forget(note: &Path) {
    if let Err(e) = std::fs::remove_file(note)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("sync: its note does not go ({e})");
    }
}

/// Why a sync stopped: git's words (or a hook's), or conflicts no model could settle (why, in a
/// few words; empty when nothing says more).
enum Stop {
    Git(GitError),
    Unsettled(String),
}

/// Notes a sync under way at `note`, with the reference HEAD was kept under (empty: none yet).
/// A note that does not write only loses the taking up of a sync cut short: said in the log.
fn note_under_way(note: &Path, kept: &str) {
    let written = note
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(note, kept));
    if let Err(e) = written {
        tracing::warn!("sync: its note does not write ({e})");
    }
}

/// Whether the repository is in conflict again (a rebase stopped on its next commit).
async fn still_in_conflict(folder: &Path) -> bool {
    matches!(alpaa_git::probe(folder).await, Probe::Repo(s) if s.conflicts() > 0)
}

/// Whether an operation is under way (a merge a hook refused to commit, a rebase stopped).
async fn mid_operation(folder: &Path) -> bool {
    matches!(alpaa_git::probe(folder).await, Probe::Repo(s) if s.operation.is_some())
}

/// Git's words for a sync that stopped, said: a remote out of reach that asks the user to sign
/// in, one only out of reach (tried again later: whatever git's words, in whatever language, a
/// fetch or a push that got no answer is a delay), or git's words.
fn failure_said(e: GitError, words: &mut Option<String>) -> SyncSaid {
    // Owned: git's words, or the error said in words, kept by the outcome.
    let (text, reach) = match e {
        GitError::Offline(w) => (w, true),
        GitError::NotPushed(why) => match *why {
            GitError::Failed(w) => (w, false),
            GitError::Offline(w) => (w, true),
            other => (other.to_string(), false),
        },
        GitError::Failed(w) => (w, false),
        GitError::Timeout => (e.to_string(), true),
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
fn hook_back(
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
