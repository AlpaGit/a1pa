//! A sync a1pa's closing (or its end) cut short, taken up at the next look: what an earlier giving
//! up held is written back first; then its own integration left halfway is given up, what was
//! written meanwhile kept (an operation of the user's is theirs, left alone); where that would
//! lose something, it is left as it is, the note kept. One left to the user before is theirs.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::{GitError, Live, Synced};

use super::ends::failure_said;
use super::note::{Note, forget, note_under_way, read_note};
use super::{SyncEnd, SyncSaid, said_of};
use crate::Inner;

/// Takes up in `folder`'s repository the sync `cut` noted at `note`, under the repository's
/// lock. Answers whether the run ends here, `end` said; each file someone wrote while a giving up
/// held it joins `beside`, with where its held version went.
pub(super) async fn take_up(
    inner: &Arc<Inner>,
    folder: &Path,
    note: &Path,
    cut: &Note,
    end: &mut SyncEnd,
    beside: &mut Vec<(String, String)>,
) -> bool {
    // a1pa closing lets this end: what it writes back is never left halfway.
    let _critical = inner.git.critical();
    // What a giving up held and did not write back (a1pa closed halfway, a failure): back
    // first. Failing again, the note stays, and the next look tries again.
    match alpaa_git::restore_held(folder).await {
        Ok((_, put)) => beside.extend(put),
        Err(e) => {
            tracing::warn!(
                "sync in {}: what it held is not back ({e})",
                folder.display()
            );
            end.said = failure_said(e, &mut end.words);
            return true;
        }
    }
    let under_way = alpaa_git::under_way(folder).await;
    if cut.parked {
        let ours = match (&cut.record, under_way) {
            (_, false) => false,
            (Some(record), true) => record.holds(folder).await,
            // Cut before its record: the sync's while it started where HEAD was kept.
            (None, true) => alpaa_git::from_kept(folder, &cut.kept).await,
        };
        if ours {
            // Left to the user before a1pa closed: still theirs, said again, never given up.
            end.said = SyncSaid::Halfway;
            end.parked = true;
            return true;
        }
        // Finished or given up by the user, or given up and started again (their own now):
        // nothing of the sync's is halfway, nothing to say; a commit that ends it syncs as any
        // other, as when a look sees the operation gone.
        forget(note);
        end.said = said_of(&Synced::default(), 0, &[]);
        return true;
    }
    if !under_way {
        return false;
    }
    // No record (a1pa ended between git stopping and its record): a merge's is taken now, as git
    // left it, when what is there says so.
    let late;
    let record = match &cut.record {
        Some(record) => Some(record),
        None => {
            late = alpaa_git::late_record(folder).await;
            late.as_ref()
        }
    };
    match alpaa_git::take_back(folder, &cut.kept, record).await {
        Ok(put) => beside.extend(put),
        Err(GitError::Stays(words)) => {
            end.said = SyncSaid::Halfway;
            end.words = words;
            end.parked = true;
            note_under_way(note, &cut.kept, record, true);
            return true;
        }
        // What it held not all back, or git still at work past its time: the note stays, and
        // the next look tries again.
        Err(e @ (GitError::NotBack(_) | GitError::Timeout)) => {
            end.said = failure_said(e, &mut end.words);
            return true;
        }
        // The user's operation (`MidOperation`): theirs, left alone.
        Err(e) => tracing::debug!("sync in {}: not taken back ({e})", folder.display()),
    }
    false
}

impl Inner {
    /// The Undo of a sync (`alpaa_git::undo`) in `folder`'s repository. One that integrates again
    /// (its undoing commit pushed over the remote's new commits) is noted under way as a sync is,
    /// a step a1pa closing lets end: cut short, it is taken up at the next look, nothing left
    /// halfway.
    pub(crate) async fn undo_sync(
        &self,
        folder: &Path,
        done: &Synced,
        live: Live<'_>,
    ) -> Result<(), GitError> {
        let stamp = alpaa_git::stamp_now();
        let integrates = done.was.is_some() && (done.pushed || done.unsure.is_some());
        if !integrates {
            return alpaa_git::undo(folder, done, stamp, live).await;
        }
        let root = self.git.root(folder);
        let note = self.sync_note(&root);
        // The note of a sync at work, or of one left to the user, is never written over; one
        // that waits only to write back what a giving up held is (that needs no note).
        let running = self
            .git
            .syncs
            .lock()
            .get(&root)
            .is_some_and(|st| st.running);
        let noted = !running && read_note(&note).is_none_or(|n| !n.parked);
        if noted {
            note_under_way(&note, &alpaa_git::kept_ref(stamp), None, false);
        }
        let went = {
            let _critical = self.git.critical();
            alpaa_git::undo(folder, done, stamp, live).await
        };
        // Left halfway (kept as it is, or what its giving up held not all back): the next look
        // takes it up.
        let held_waits = matches!(
            &went,
            Err(GitError::NotPushed(why)) if matches!(**why, GitError::NotBack(_) | GitError::Timeout)
        );
        if noted && !held_waits && !alpaa_git::under_way(folder).await {
            forget(&note);
        }
        went
    }
}
