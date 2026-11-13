//! A sync, from its fetch to its push: the rounds of `alpaa_git::sync`, its conflicts resolved
//! between them, a failure that takes its integration back without losing anything (or leaves it
//! as it is), a hook's no sent back to the agent.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::{GitError, Op, Probe, Progress, Record, Synced};
use tokio_util::sync::CancellationToken;

use super::{SyncEnd, SyncSaid, Syncing, said_of};
use crate::Inner;
use crate::conversations::Out;
use crate::git::GitUpdate;
use crate::resolve::{ForSync, Resolving};

/// The bytes of a hook's words sent back to the agent at most: its last ones (a linter's
/// summary ends its output).
const WORDS_MOST: usize = 8 * 1024;

/// Syncs `folder`'s repository (its top `root`), for conversation `by` when one made the
/// commit. Noted under way all along (`Inner::sync_note`): cut short, it is taken up again. The
/// user's Stop (`Engine::stop_resolving`) reaches it at any step.
pub(super) async fn run(
    inner: &Arc<Inner>,
    folder: &Path,
    root: &Path,
    by: Option<&str>,
) -> SyncEnd {
    let stop = CancellationToken::new();
    // A handle on the same token: the repository's state stops it, the run watches it.
    inner.sync_stop(root, Some(stop.clone()));
    let end = rounds(inner, folder, root, by, &stop).await;
    inner.sync_stop(root, None);
    end
}

async fn rounds(
    inner: &Arc<Inner>,
    folder: &Path,
    root: &Path,
    by: Option<&str>,
    stop: &CancellationToken,
) -> SyncEnd {
    let note = inner.sync_note(root);
    // One cut short: the reference it kept before its integration, which it may have left
    // halfway, and what that integration left.
    let cut = read_note(&note).filter(|n| !n.kept.is_empty());
    let send = |s: Syncing| inner.tell_syncing(root, s);
    let live = |p: Progress| {
        if let Progress::Phase(phase) = p {
            send(Syncing::Phase(phase));
        }
    };
    let halt = || stop.is_cancelled();
    let stamp = crate::conversations::now_ms().max(0) as u64;
    let lock = inner.git.of(folder);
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
        parked: false,
    };
    let mut done = Synced::default();
    // Cut short halfway through its integration (conflicts, a merge settled but not committed):
    // its own operation taken back, what was written meanwhile kept (an operation of the user's
    // is theirs, left alone); where that would lose something, left as it is, the note kept;
    // then synced again from the start, where it knows its branch and its remote again, unless
    // the user turned it off meanwhile.
    if let Some(cut) = &cut {
        let _guard = lock.lock().await;
        // What a giving up held and did not write back (a1pa closed halfway, a failure): back
        // first. Failing again, the note stays, and the next look tries again.
        if let Err(e) = alpaa_git::restore_held(folder).await {
            tracing::warn!(
                "sync in {}: what it held is not back ({e})",
                folder.display()
            );
            end.said = failure_said(e, &mut end.words);
            return end;
        }
        let under_way = mid_operation(folder).await;
        if cut.parked && under_way {
            let ours = match &cut.record {
                Some(record) => record.holds(folder).await,
                None => true,
            };
            if ours {
                // Left to the user before a1pa closed: still theirs, said again, never given up.
                end.said = SyncSaid::Halfway;
                end.parked = true;
                return end;
            }
            // Given up and started again by the user: their own operation, nothing to say.
            forget(&note);
            end.said = said_of(&Synced::default(), 0, &[]);
            return end;
        }
        if under_way && !cut.parked {
            match alpaa_git::take_back(folder, &cut.kept, cut.record.as_ref()).await {
                Ok(()) => {}
                Err(GitError::Stays(words)) => {
                    end.said = SyncSaid::Halfway;
                    end.words = words;
                    end.parked = true;
                    note_under_way(&note, &cut.kept, cut.record.as_ref(), true);
                    return end;
                }
                // The user's operation (`MidOperation`): theirs, left alone.
                Err(e) => tracing::debug!("sync in {}: not taken back ({e})", folder.display()),
            }
        }
    }
    // Under way from here, with the reference its integration will keep HEAD under, noted before
    // it is made (noted after the taking back: cut short again before it, it is taken up again).
    // Allocated: the reference's name, once.
    let kept_at = alpaa_git::kept_ref(stamp);
    note_under_way(&note, &kept_at, None, false);
    if cut.is_some() && inner.sync_off(folder) {
        end.said = said_of(&done, 0, &[]);
        forget(&note);
        return end;
    }
    let mut conflicts = 0;
    let failed = loop {
        let went = {
            let _guard = lock.lock().await;
            let went = alpaa_git::sync(folder, stamp, &mut done, &live, &halt).await;
            // HEAD kept, and what its integration left: noted with the sync, for its Undo and
            // its giving up once taken up again.
            if let Some(kept) = &done.kept {
                note_under_way(&note, kept, done.record.as_ref(), false);
            }
            went
        };
        match went {
            Ok(()) => break None,
            Err(GitError::Conflicts) => {}
            Err(GitError::Stopped) => break Some(Stop::Stopped),
            Err(e) => break Some(Stop::Git(e)),
        }
        // The panel shows the conflicts it stopped on, not the look before them.
        let probe = inner.probe_git(folder).await;
        inner.tell_repo(root, &GitUpdate::Probe(probe));
        if stop.is_cancelled() {
            break Some(Stop::Stopped);
        }
        // The operation given up and started again by the user meanwhile is theirs: nothing of
        // it is resolved or gone on with here.
        if let Some(record) = &done.record
            && !record.holds(folder).await
        {
            break Some(Stop::Theirs);
        }
        if at.is_none() {
            // A handle on the same token: the repository's map stops it, the resolution watches
            // it. Keyed by the repository the sync works in, whichever folder asked.
            at = Some(inner.git.start_resolving(root, stop.clone()));
        }
        let resolving = |r: Resolving| match r {
            Resolving::File { at, of, path, .. } => send(Syncing::Resolving { at, of, path }),
            Resolving::Continuing(_) => send(Syncing::Phase(alpaa_git::Phase::Committing)),
            _ => {}
        };
        // The remote's versions kept beside carry its name (`origin`): read by the round that
        // integrated. Each file a1pa writes joins the record, noted at once.
        // Conflicts of its own come only past its kept reference.
        let Some(kept) = done.kept.as_deref() else {
            break Some(Stop::Theirs);
        };
        let noted = |r: Option<&Record>| note_under_way(&note, kept, r, false);
        let others = std::sync::atomic::AtomicBool::new(false);
        let sync = ForSync {
            remote: Some(done.remote.as_str()).filter(|r| !r.is_empty()),
            record: &mut done.record,
            noted: &noted,
            others: &others,
        };
        let r = crate::resolve::resolve(inner, folder, by, Some(sync), stop, &resolving).await;
        // Someone's work staged meanwhile: theirs, never committed into the integration, which
        // is given up with it kept; their commit syncs later.
        if others.load(std::sync::atomic::Ordering::Relaxed) {
            break Some(Stop::Theirs);
        }
        conflicts += r.conflicts;
        end.resolved.extend(r.files);
        end.both.extend(r.both);
        // The model of the latest round that resolved any.
        if r.pick.is_some() {
            end.pick = r.pick;
        }
        if r.stopped {
            break Some(Stop::Stopped);
        }
        if let Some(f) = r.failure {
            // An outage, or every model at its limit: only a delay, tried again later.
            end.again = matches!(
                f,
                crate::commit_msg::Failure::Down | crate::commit_msg::Failure::Limit(_)
            );
            break Some(Stop::Unsettled(super::said::failure_words(&f)));
        }
        if let Some((file, _)) = r.left.first() {
            break Some(Stop::Unsettled(
                super::said::why_left().replace("{file}", file),
            ));
        }
        match r.continued {
            // On to the push, or to the next commit a rebase stopped on: the panel shows the
            // repository as the operation left it, no longer the conflicts it stopped on.
            Some(Ok(())) => {
                let probe = inner.probe_git(folder).await;
                inner.tell_repo(root, &GitUpdate::Probe(probe));
            }
            Some(Err(e)) if still_in_conflict(folder).await => {
                tracing::debug!("sync in {}: stopped again ({e})", folder.display());
            }
            // A hook of the user's that said no is `GitError::Hook`, named by git's trace.
            Some(Err(e)) => break Some(Stop::Git(e)),
            // Nothing a model could settle, nothing gone on.
            None => break Some(Stop::Unsettled(String::new())),
        }
    };
    if let Some(at) = &at {
        inner.git.end_resolving(at);
    }
    // Where giving the integration up would lose something, or git refused: left as it is (git's
    // words, when it said any).
    let mut stays: Option<Option<String>> = None;
    // What it held could not all be written back: kept in the git folder, the note too, written
    // back at the next look.
    let mut not_back = None;
    if failed.is_some()
        && let Some(kept) = &done.kept
    {
        // Nothing left halfway: an integration of its own stopped is given up, what was written
        // meanwhile kept (an agent's, the user's), what a1pa wrote taken back with it.
        let _guard = lock.lock().await;
        if mid_operation(folder).await {
            match alpaa_git::take_back(folder, kept, done.record.as_ref()).await {
                Ok(()) => {}
                Err(GitError::Stays(words)) => stays = Some(words),
                Err(GitError::MidOperation) => {}
                Err(e) => {
                    tracing::warn!(
                        "sync in {}: what it held is not back ({e})",
                        folder.display()
                    );
                    not_back = Some(e);
                }
            }
        }
        done.head = alpaa_git::head_of(folder).await;
        // Back where HEAD was kept: nothing of it stays integrated, nothing to take back.
        if let Some(kept) = &done.kept
            && stays.is_none()
            && !done.pushed
            && alpaa_git::commit_of(folder, kept).await == done.head
        {
            done.integrated = false;
        }
    }
    let held_waits = not_back.is_some();
    end.said = match failed {
        None => said_of(&done, conflicts, &end.both),
        Some(Stop::Git(GitError::Hook(said))) => {
            let alpaa_git::HookSaid { hook, words } = *said;
            // A pre-rebase's no is fixed by no commit: the agent is not asked to.
            let sent = hook != "pre-rebase"
                && inner.hook_goes(root, &words)
                && hook_back(inner, folder, by, &done.branch, &hook, &words);
            if sent {
                inner.hook_sent(root, &words);
            }
            end.words = Some(words);
            SyncSaid::Hook { hook, sent }
        }
        Some(_) if stays.is_some() => SyncSaid::Halfway,
        Some(_) if let Some(e) = not_back.take() => failure_said(e, &mut end.words),
        Some(Stop::Stopped) => SyncSaid::Stopped,
        // The user's own operation: nothing of the sync's to say.
        Some(Stop::Theirs) => said_of(&Synced::default(), 0, &[]),
        Some(Stop::Unsettled(why)) => SyncSaid::Unsettled(why),
        Some(Stop::Git(e)) => failure_said(e, &mut end.words),
    };
    if let Some(words) = stays {
        // Git's refusal joins what is said in the detail; the note stays, for the look that
        // sees the operation gone (the user finished it or gave it up).
        end.words = match (end.words.take(), words) {
            (Some(said), Some(git)) => Some(format!("{said}\n\n{git}")),
            (said, git) => said.or(git),
        };
        end.parked = true;
    }
    end.again |= matches!(end.said, SyncSaid::Offline(_));
    // Its note kept for the next look: as a pause (the operation left to the user), or for what
    // waits in the git folder to be written back.
    let keep_note = held_waits;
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
    // Shared: the panel's Undo and the palette's hold the same. None while the integration stays
    // under way: an Undo would find it there and refuse.
    // The record served the giving up only: the Undo, kept as long as it is offered, never reads
    // it.
    done.record = None;
    end.undo =
        (done.undoable() && !end.parked).then(|| Op::Unsync(Arc::new(std::mem::take(&mut done))));
    match (end.parked, keep_note) {
        (true, _) => {
            if let Some(n) = read_note(&note) {
                note_under_way(&note, &n.kept, n.record.as_ref(), true);
            }
        }
        (false, true) => {}
        (false, false) => forget(&note),
    }
    end
}

/// Nothing is left halfway now: no longer under way.
pub(super) fn forget(note: &Path) {
    if let Err(e) = std::fs::remove_file(note)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("sync: its note does not go ({e})");
    }
}

/// Why a sync stopped: git's words (or a hook's), conflicts no model could settle (why, in a
/// few words; empty when nothing says more), the user's Stop, or an operation that is the
/// user's own now.
enum Stop {
    Git(GitError),
    Unsettled(String),
    Stopped,
    Theirs,
}

/// A sync's note, as `note_under_way` wrote it.
struct Note {
    kept: String,
    record: Option<Record>,
    /// Its integration was left to the user (`SyncSaid::Halfway`): never given up after a
    /// restart while it is under way.
    parked: bool,
}

/// What marks a note's first line once its integration is left to the user.
const PARKED: &str = "\tparked";

/// The note at `note`, when there is one: the reference HEAD was kept under (its first line,
/// empty while none yet, `PARKED` after it once left to the user), then what the integration
/// left (`Record::to_bytes`).
fn read_note(note: &Path) -> Option<Note> {
    let bytes = std::fs::read(note).ok()?;
    let (first, record) = match bytes.iter().position(|b| *b == b'\n') {
        Some(at) => (&bytes[..at], Record::from_bytes(&bytes[at + 1..])),
        None => (&bytes[..], None),
    };
    let first = String::from_utf8_lossy(first);
    let (kept, parked) = match first.strip_suffix(PARKED) {
        Some(kept) => (kept, true),
        None => (first.as_ref(), false),
    };
    Some(Note {
        // Owned: the run keeps the reference's name.
        kept: kept.to_string(),
        record,
        parked,
    })
}

/// Notes a sync under way at `note`, with the reference HEAD was kept under (empty: none yet),
/// whether its integration is left to the user, and what that integration left, written whole
/// or not at all. A note that does not write only loses the taking up of a sync cut short:
/// said in the log.
fn note_under_way(note: &Path, kept: &str, record: Option<&Record>, parked: bool) {
    // Allocated: the note's few bytes (a reference, the record of a conflict), once a change.
    let mut bytes = kept.as_bytes().to_vec();
    if parked {
        bytes.extend_from_slice(PARKED.as_bytes());
    }
    if let Some(record) = record {
        bytes.push(b'\n');
        bytes.extend(record.to_bytes());
    }
    if let Err(e) = crate::saver::write_atomic(note, &bytes) {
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
