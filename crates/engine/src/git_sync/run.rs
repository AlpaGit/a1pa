//! A sync, from its fetch to its push: the rounds of `alpaa_git::sync`, its conflicts resolved
//! between them, a failure that takes its integration back without losing anything (or leaves it
//! as it is), a hook's no sent back to the agent.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alpaa_git::{GitError, Op, Phase, Progress, Record, Synced};
use tokio_util::sync::CancellationToken;

use super::ends::{failure_said, hook_back};
use super::note::{CopyRequest, forget, note_copy, note_under_way, read_note, start_copy};
use super::{SyncEnd, SyncSaid, Syncing, said_of};
use crate::Inner;
use crate::git::GitUpdate;
use crate::resolve::{ForSync, Resolving};

/// How long a git left to run on alone is waited for in silence: past it, it is said (a hook that
/// waits for ever needs the user).
pub(super) const LONG_ALONE: Duration = Duration::from_secs(600);

mod copy;
pub(super) use copy::{CopyOutcome, copy};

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
    let request = read_note(&inner.sync_note(root)).and_then(|note| note.copy);
    let by = request
        .as_ref()
        .and_then(|request| request.by.as_deref())
        .or(by);
    let end = rounds(inner, folder, root, by, &stop, request.as_ref(), None).await;
    inner.sync_stop(root, None);
    end
}

/// Why a sync stopped: git's words (or a hook's), conflicts no model could settle (why, in a
/// few words; empty when nothing says more), the user's Stop, an operation that is the user's own
/// now, or someone's work in the tree meanwhile (staged, or changed where git would commit it).
enum Stop {
    Git(GitError),
    Unsettled(String),
    Stopped,
    Theirs,
    Others,
}

/// The repository is no longer resolving even when an interrupted run unwinds.
struct Resolution<'a> {
    inner: &'a Inner,
    active: crate::git::Resolution,
}

impl Drop for Resolution<'_> {
    fn drop(&mut self) {
        self.inner.git.end_resolving(&self.active);
    }
}

async fn rounds(
    inner: &Arc<Inner>,
    folder: &Path,
    root: &Path,
    by: Option<&str>,
    stop: &CancellationToken,
    request: Option<&CopyRequest>,
    mut initial_error: Option<&mut CopyOutcome>,
) -> SyncEnd {
    let copy = request.map(|request| &request.copy);
    let note = inner.sync_note(root);
    // One cut short: the reference it kept before its integration, which it may have left
    // halfway, and what that integration left.
    let cut = read_note(&note).filter(|n| !n.kept.is_empty());
    let send = |s: Syncing| {
        if let Some(copy) = copy {
            // Copied: both panels show the same step; each event owns it.
            inner.tell_syncing(&copy.path, s.clone());
        }
        inner.tell_syncing(root, s);
    };
    // Its integration, from its start until it is recorded, is a step a1pa closing lets end.
    let integrating = parking_lot::Mutex::new(None);
    let live = |p: Progress| {
        if let Progress::Phase(phase) = p {
            *integrating.lock() = (phase == Phase::Integrating).then(|| inner.git.critical());
            send(Syncing::Phase(phase));
        }
    };
    let halt = || stop.is_cancelled();
    let stamp = crate::conversations::now_ms().max(0) as u64;
    let lock = inner.git.of(folder);
    let mut at = None;
    let mut end = SyncEnd {
        // Owned only for a copy: its result outlives the borrowed copy's metadata.
        folder: copy.map(|copy| copy.repo.clone()),
        said: SyncSaid::Undone,
        resolved: Vec::new(),
        pick: None,
        both: Vec::new(),
        words: None,
        // Read at the end, for the files a model resolved only (`SyncEnd::before`).
        before: None,
        undo: None,
        over: None,
        again: false,
        left: None,
        parked: false,
        clean_first: false,
        pushed: false,
    };
    let mut done = Synced::default();
    let mut completed = false;
    // Each file someone wrote while a giving up held it, and where its held version went: said
    // at the end. Built only when one did, a few.
    let mut beside: Vec<(String, String)> = Vec::new();
    // Cut short halfway through its integration: taken back as it is safe to, then synced again
    // from the start, where it knows its branch and its remote again, unless the user turned it
    // off meanwhile.
    if let Some(cut) = &cut {
        let _guard = lock.lock().await;
        // A git the cut left to run on alone is waited for: what it writes is nobody's work.
        // Still at work: tried again later (the next look), the note kept, the lock let go.
        if !alpaa_git::settle(folder, Duration::ZERO).await {
            // Said nothing while it works, ten minutes at most (a hook that waits for ever).
            end.said = match alpaa_git::running_long(folder, LONG_ALONE).await {
                true => failure_said(GitError::Timeout, &mut end.words),
                false => said_of(&done, 0, &[]),
            };
            end.again = true;
            return end;
        }
        if super::resume::take_up(inner, folder, &note, cut, &mut end, &mut beside).await {
            // Someone's writes over what a giving up held: said over anything that asks nothing.
            if !beside.is_empty() && !end.said.asks() {
                end.said = SyncSaid::Beside(beside);
            }
            return end;
        }
        if let Some(request) = request
            && let Some(before) =
                super::resume::finished_copy(folder, cut, request, &mut done).await
        {
            end.before = Some(before);
            completed = true;
        }
    }
    // Allocated: one backup name, also published atomically with a copy's immutable request.
    let kept_at = alpaa_git::kept_ref(stamp);
    if let Some(request) = request.filter(|_| !completed)
        && let Err(error) = start_copy(&note, &kept_at, request)
    {
        // Owned diagnostic: no merge starts without its explicit recovery request on disk.
        let error = GitError::Failed(error.to_string());
        if let Some(outcome) = initial_error.as_deref_mut() {
            outcome.failure = Some(error.clone());
        }
        end.said = failure_said(error, &mut end.words);
        return end;
    }
    if completed && let Err(error) = note_copy(&note, None) {
        tracing::warn!("sync: its completed copy request could not be cleared ({error})");
    }
    // Under way from here, with the reference its integration will keep HEAD under, noted before
    // it is made (noted after the taking back: cut short again before it, it is taken up again).
    if request.is_none() {
        note_under_way(&note, &kept_at, None, false);
    }
    if copy.is_none() && cut.is_some() && inner.sync_off(folder) {
        end.said = said_of(&done, 0, &[]);
        forget(&note);
        return end;
    }
    let mut conflicts = 0;
    let mut first = copy.filter(|_| !completed);
    if completed && let Some(outcome) = initial_error.as_deref_mut() {
        outcome.merged = true;
    }
    let failed = loop {
        let initial = first.take();
        let went = {
            let _guard = lock.lock().await;
            let went = match initial {
                Some(_) if stop.is_cancelled() => Err(GitError::Stopped),
                Some(copy) => match copy.target_branch() {
                    Some(into) => match request {
                        Some(request)
                            if request.copy.repo == root
                                && alpaa_git::head_of(&copy.path).await.as_deref()
                                    == Some(request.head.as_str()) =>
                        {
                            alpaa_git::worktree::integrate_synced(
                                &request.head,
                                root,
                                into,
                                stamp,
                                &mut done,
                                &live,
                            )
                            .await
                        }
                        _ => Err(GitError::Failed(super::said::copy_changed().to_owned())),
                    },
                    None => Err(GitError::NotACopy),
                },
                // The requested merge still runs with automatic syncing off, or while a turn
                // works elsewhere in the repository; only the remote sync waits.
                None if copy.is_some() && (inner.sync_off(folder) || inner.at_work_in(root)) => {
                    done.head = alpaa_git::head_of(folder).await;
                    Ok(())
                }
                None => alpaa_git::sync(folder, stamp, &mut done, &live, &halt).await,
            };
            // HEAD kept, and what its integration left: noted with the sync, for its Undo and
            // its giving up once taken up again.
            if let Some(kept) = &done.kept {
                note_under_way(&note, kept, done.record.as_ref(), false);
            }
            // Recorded: a1pa closing no longer waits on it.
            *integrating.lock() = None;
            went
        };
        if initial.is_some()
            && let Err(e) = &went
            && *e != GitError::Conflicts
            && let Some(error) = initial_error.as_deref_mut()
        {
            // Copied: the action keeps the original error type; the sync says its own end.
            error.failure = Some(e.clone());
        }
        match went {
            Ok(()) if initial.is_some() => {
                if let Err(error) = note_copy(&note, None) {
                    tracing::warn!(
                        "sync: its completed copy request could not be cleared ({error})"
                    );
                }
                if let Some(outcome) = initial_error.as_deref_mut() {
                    outcome.merged = true;
                }
                continue;
            }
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
            at = Some(Resolution {
                inner,
                active: inner.git.start_resolving(root, stop.clone()),
            });
        }
        let resolving = |r: Resolving| match r {
            Resolving::File { at, of, path, .. } => send(Syncing::Resolving { at, of, path }),
            Resolving::Continuing(_) => send(Syncing::Phase(Phase::Committing)),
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
            // The other side of the first merge is the copy; later conflicts are the remote's.
            remote: if initial.is_some() {
                Some("copy")
            } else {
                Some(done.remote.as_str()).filter(|r| !r.is_empty())
            },
            record: &mut done.record,
            noted: &noted,
            others: &others,
        };
        let r = crate::resolve::resolve(inner, folder, by, Some(sync), stop, &resolving).await;
        // Someone's work staged meanwhile: theirs, never committed into the integration, which
        // is given up with it kept; the sync goes on once the tree is clean.
        if others.load(std::sync::atomic::Ordering::Relaxed) {
            break Some(Stop::Others);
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
                // Allocated: the line's few words.
                super::said::why_left().replace("{file}", file),
            ));
        }
        match r.continued {
            // On to the push, or to the next commit a rebase stopped on. The panel had its look
            // just before (the files resolved, `resolve`), and has the next at the conflicts the
            // next round stops on, or at the end: a look between costs git processes for nothing.
            Some(Ok(())) => {
                if initial.is_some()
                    && let Err(error) = note_copy(&note, None)
                {
                    tracing::warn!(
                        "sync: its completed copy request could not be cleared ({error})"
                    );
                }
                if initial.is_some()
                    && let Some(outcome) = initial_error.as_deref_mut()
                {
                    outcome.merged = true;
                }
            }
            // Git still at work past its time: no new record yet, nothing read of what it
            // leaves; the look that finds it over takes it up.
            Some(Err(GitError::Timeout)) => break Some(Stop::Git(GitError::Timeout)),
            Some(Err(e)) if alpaa_git::in_conflict(folder).await => {
                tracing::debug!("sync in {}: stopped again ({e})", folder.display());
            }
            // A hook of the user's that said no is `GitError::Hook`, named by git's trace.
            Some(Err(e @ GitError::Hook(_))) => break Some(Stop::Git(e)),
            // Refused for changes someone made meanwhile (a rebase does not go on over them):
            // theirs, kept, as when they staged them.
            Some(Err(_)) if alpaa_git::unstaged(folder).await => break Some(Stop::Others),
            Some(Err(e)) => break Some(Stop::Git(e)),
            // Nothing a model could settle, nothing gone on.
            None => break Some(Stop::Unsettled(String::new())),
        }
    };
    drop(at);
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
        // meanwhile kept (an agent's, the user's), what a1pa wrote taken back with it. a1pa
        // closing lets it end.
        let _guard = lock.lock().await;
        let _critical = inner.git.critical();
        // Git still at work past its time (a hook that runs long): nothing is given up under
        // it, the note kept for the look that finds it over. An integration past its time has
        // no record even once git is over: that look takes it again from what git left.
        let past_time = matches!(failed, Some(Stop::Git(GitError::Timeout)));
        if past_time || !alpaa_git::settle(folder, Duration::ZERO).await {
            not_back = Some(GitError::Timeout);
        } else if alpaa_git::under_way(folder).await {
            match alpaa_git::take_back(folder, kept, done.record.as_ref(), &mut beside).await {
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
            if let Some(outcome) = initial_error.as_deref_mut() {
                outcome.merged = false;
            }
        }
    }
    if matches!(failed, Some(Stop::Theirs))
        && let Some(outcome) = initial_error.as_deref_mut()
    {
        outcome.merged = false;
    }
    let held_waits = not_back.is_some();
    let past_time =
        matches!(failed, Some(Stop::Git(GitError::Timeout))) || not_back == Some(GitError::Timeout);
    // Past its time and still at work alone: waited for, said nowhere, unless for more than ten
    // minutes (a hook that waits for ever). Past its time and ended (a status of a very large
    // repository): said, git took too long.
    let waiting = past_time
        && !alpaa_git::settle(folder, Duration::ZERO).await
        && !alpaa_git::running_long(folder, LONG_ALONE).await;
    end.said = match failed {
        Some(_) if waiting => super::ends::waiting(),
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
        // Someone's work, kept: integrated once the tree is clean, as changes under way hold it.
        Some(Stop::Others) => SyncSaid::Changes,
        // The user's own operation: nothing of the sync's to say.
        Some(Stop::Theirs) => said_of(&Synced::default(), 0, &[]),
        Some(Stop::Unsettled(why)) => SyncSaid::Unsettled(why),
        Some(Stop::Git(e)) => failure_said(e, &mut end.words),
    };
    // Read before a line of what was held takes the place of what it says. A git still at work
    // past its time is waited for as the network is: tried again a while later.
    end.again |= matches!(end.said, SyncSaid::Offline(_)) || past_time;
    end.clean_first = end.said == SyncSaid::Changes;
    end.pushed = matches!(end.said, SyncSaid::Synced { pushed: true, .. });
    // Someone's writes over what a giving up held: said over anything that asks nothing.
    if !beside.is_empty() && !end.said.asks() {
        end.said = SyncSaid::Beside(beside);
    }
    if let Some(words) = stays {
        // Git's refusal joins what is said in the detail; the note stays, for the look that
        // sees the operation gone (the user finished it or gave it up).
        end.words = match (end.words.take(), words) {
            // Allocated: the detail's words, once.
            (Some(said), Some(git)) => Some(format!("{said}\n\n{git}")),
            (said, git) => said.or(git),
        };
        end.parked = true;
    }
    // Its note kept for the next look: as a pause (the operation left to the user), or for what
    // waits in the git folder to be written back.
    // A temporary resolver outage must retain the same explicit copy request for its retry.
    let keep_note =
        held_waits || (end.again && read_note(&note).is_some_and(|note| note.copy.is_some()));
    if (end.parked || keep_note)
        && let Some(outcome) = initial_error
    {
        outcome.merged = false;
    }
    if done.held == Some(alpaa_git::Held::Rewritten) {
        // Taken: held before anything was pushed, its Undo has no use for it.
        end.over = done.was.take();
    }
    // What the files a model resolved are shown against: HEAD as it was kept before the
    // integration they were resolved in (a file is resolved only past it). Nothing resolved,
    // nothing read.
    if end.before.is_none()
        && !end.resolved.is_empty()
        && let Some(kept) = &done.kept
    {
        end.before = alpaa_git::commit_of(folder, kept).await;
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
    // None either while what it held waits, or git is still at work: the next look comes first.
    end.undo = (done.undoable() && !end.parked && !keep_note)
        .then(|| Op::Unsync(Arc::new(std::mem::take(&mut done))));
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
