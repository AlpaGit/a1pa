//! A requested immutable copy revision entering the sync rounds, with its merge's outcome
//! retained separately from a remote rebase that can rewrite its commits.

use super::*;

/// A copy uses the sync's recording, resolver, giving up and Undo. Its Stop is shared by
/// the copy's panel and the main repository's panel.
pub(in super::super) async fn copy(
    inner: &Arc<Inner>,
    request: CopyRequest,
    stop: &CancellationToken,
) -> (SyncEnd, CopyOutcome) {
    let mut outcome = CopyOutcome::default();
    let copy = &request.copy;
    let end = rounds(
        inner,
        &copy.repo,
        &copy.repo,
        request.by.as_deref(),
        stop,
        Some(&request),
        Some(&mut outcome),
    )
    .await;
    outcome.requested = Some(request.head);
    (end, outcome)
}

/// The requested merge's result before a remote rebase can rewrite its commits. A rollback
/// to the backup clears its success again.
#[derive(Default)]
pub(in super::super) struct CopyOutcome {
    pub(in super::super) failure: Option<GitError>,
    pub(in super::super) merged: bool,
    pub(in super::super) requested: Option<String>,
}
