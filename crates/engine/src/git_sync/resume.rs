//! A sync a1pa's closing (or its end) cut short, taken up at the next look: what an earlier giving
//! up held is written back first; then its own integration left halfway is given up, what was
//! written meanwhile kept (an operation of the user's is theirs, left alone); where that would
//! lose something, it is left as it is, the note kept. One left to the user before is theirs.

use std::path::Path;
use std::sync::Arc;

use alpaa_git::{GitError, Synced};

use super::ends::failure_said;
use super::note::{Note, forget, note_under_way};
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
            (None, true) => true,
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
        Err(e @ GitError::NotBack(_)) => {
            end.said = failure_said(e, &mut end.words);
            return true;
        }
        // The user's operation (`MidOperation`): theirs, left alone.
        Err(e) => tracing::debug!("sync in {}: not taken back ({e})", folder.display()),
    }
    false
}
