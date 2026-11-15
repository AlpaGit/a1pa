//! How a memory opens: its store opened and repaired, a page a crash left open closed, its
//! state and views taken back as they were saved, and the summaries still due started.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use alpaa_core::Part;
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::state::State;
use super::{CompactorHost, Limits, Memory, Owner, Shared, Summaries, UNWRITTEN};
use crate::store::{MsgRecord, Store, StoreError};
use crate::view::View;

impl Memory {
    /// Opens a conversation's folder (created if needed), within a tokio runtime.
    pub fn open(dir: &Path, host: Arc<dyn CompactorHost>) -> Result<Memory, StoreError> {
        Memory::open_with(dir, host, Limits::default())
    }

    pub fn open_with(
        dir: &Path,
        host: Arc<dyn CompactorHost>,
        limits: Limits,
    ) -> Result<Memory, StoreError> {
        Memory::open_in(dir, None, host, limits, false, Summaries::default())
    }

    /// `open`, for an imported conversation: opening and reading it make no call. While its
    /// journal ends on imported messages (nothing written since its import), its imports' side
    /// waits, held, until the chat logs a message of its own (docs/MEMORY.md §4.4, §9).
    pub fn open_imported(dir: &Path, host: Arc<dyn CompactorHost>) -> Result<Memory, StoreError> {
        Memory::open_in(
            dir,
            None,
            host,
            Limits::default(),
            true,
            Summaries::default(),
        )
    }

    /// `open` (or `open_imported`), its summaries as Smart-Compact has them
    /// (docs/MEMORY.md §9 bis): off, nothing builds and no call is made from the start.
    pub fn open_as(
        dir: &Path,
        host: Arc<dyn CompactorHost>,
        imported: bool,
        summaries: Summaries,
    ) -> Result<Memory, StoreError> {
        Memory::open_in(dir, None, host, Limits::default(), imported, summaries)
    }

    /// `held`: the folder's lock, kept by a fork that wrote it (`Store::into_lock`).
    pub(super) fn open_in(
        dir: &Path,
        held: Option<std::fs::File>,
        host: Arc<dyn CompactorHost>,
        limits: Limits,
        imported: bool,
        summaries: Summaries,
    ) -> Result<Memory, StoreError> {
        let rt = tokio::runtime::Handle::try_current().map_err(|_| StoreError::NoRuntime)?;
        let (mut store, saved, opening) = Store::open_holding(dir, held)?;
        let (m, t) = (&opening.main, &opening.tree);
        if m.damaged + t.damaged > 0 || !m.dropped.is_empty() || !t.dropped.is_empty() {
            tracing::warn!(
                "memory {}: damage found and repaired on open: {opening:?}",
                dir.display()
            );
        } else if opening.reindexed || opening.no_view || m.cut + t.cut + m.headers + t.headers > 0
        {
            tracing::info!("memory {}: repaired on open: {opening:?}", dir.display());
        }
        // Pages a crash left open (no last page) are closed as they are: what was typed is kept.
        let mut logged = store.logged();
        if logged > 0
            && let Ok(Some(last)) = store.message(logged - 1)
            && last.more
        {
            let close = MsgRecord {
                text: String::new(),
                more: false,
                images: vec![],
                line: None,
                ..last
            };
            store.append_messages(&[close])?;
            logged = store.logged();
        }
        // A message that can't be read counts as imported: holding makes no call, and the chat's
        // next message lets go.
        let unwritten = imported
            && logged.checked_sub(1).is_none_or(|last| {
                store
                    .message(last)
                    .ok()
                    .flatten()
                    .is_none_or(|r| r.imported)
            });
        let blob = saved.as_ref().map(|s| s.state.clone()).unwrap_or_default();
        let mut st = State {
            store,
            count: logged,
            open: 0,
            nodes: HashMap::new(),
            unsaved: HashMap::new(),
            view: View::new(limits.high),
            seen: View::new(limits.seen),
            ready: [Vec::new(), Vec::new()],
            busy: HashMap::new(),
            retry: HashMap::new(),
            tries: HashMap::new(),
            sides: HashMap::new(),
            hold: [None, unwritten.then(|| UNWRITTEN.to_string())],
            off: summaries == Summaries::Off,
            behind: summaries.behind().min(logged),
            done: false,
            waiters: Vec::new(),
            blob,
            timer: None,
        };
        let (view_kept, seen_kept) = match &saved {
            Some(s) => {
                // No saved compactions' view yet: the chat's lines, without its batch.
                let seen = if s.seen.parts.is_empty() && !s.view.parts.is_empty() {
                    crate::store::KeptView {
                        parts: s.view.parts.clone(),
                        batch: false,
                    }
                } else {
                    s.seen.clone()
                };
                (Some(s.view.clone()), Some(seen))
            }
            None => (None, None),
        };
        let (parts, size, batch) = st.open(view_kept.as_ref());
        (st.view.parts, st.view.size, st.view.batch) = (parts, size, batch);
        let (parts, size, batch) = st.open(seen_kept.as_ref());
        (st.seen.parts, st.seen.size, st.seen.batch) = (parts, size, batch);
        let mut todo = Vec::new();
        for root in Part::roots(st.count) {
            st.todo(root, &mut todo);
        }
        for p in todo {
            st.ready(p, true);
        }
        st.fit(false);
        st.save();
        let shared = Arc::new(Shared {
            state: Mutex::new(st),
            host,
            rt,
            stop: CancellationToken::new(),
            urgent: Notify::new(),
            limits,
            alive: AtomicUsize::new(0),
            quiet: Notify::new(),
        });
        shared.pump();
        Ok(Memory {
            owner: Arc::new(Owner(shared)),
        })
    }
}
