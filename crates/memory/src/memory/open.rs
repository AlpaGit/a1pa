//! Recover the journal and the conversation's opaque state under one folder lock.

use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;

use super::{Memory, State};
use crate::store::{MsgRecord, Store, StoreError};

impl Memory {
    /// Opens a conversation's folder, creating it if needed. A branch that reads its past in its
    /// parent's journal opens with it instead (`open_on`): alone, its pages would be misnumbered.
    pub fn open(dir: &Path) -> Result<Memory, StoreError> {
        if super::base_of(dir)?.is_some() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a branch's journal opens with its parent's",
            )
            .into());
        }
        Self::open_own(dir)
    }

    /// The folder's own journal, recovered, with no past of another.
    pub(super) fn open_own(dir: &Path) -> Result<Memory, StoreError> {
        let (mut store, saved, opening) = Store::open(dir)?;
        let m = &opening.main;
        if m.damaged > 0 || !m.dropped.is_empty() {
            tracing::warn!("journal {}: damage on open: {opening:?}", dir.display());
        } else if opening.reindexed || m.cut + m.headers > 0 {
            tracing::info!("journal {}: repaired on open: {opening:?}", dir.display());
        }

        // A crash can leave a multi-page message without its last page. Close it in place
        // by appending an empty final page, preserving every existing byte and id.
        let logged = store.logged();
        if logged > 0
            && let Some(last) = store.message(logged - 1).or_else(|e| {
                if e.kind() != std::io::ErrorKind::InvalidData {
                    return Err(e);
                }
                tracing::warn!("reading the last journal page: {e}");
                Ok(None)
            })?
            && last.more
        {
            store.append_messages(&[MsgRecord {
                text: String::new(),
                more: false,
                images: Vec::new(),
                ..last
            }])?;
        }
        let needs_save = opening.reindexed
            || saved
                .as_ref()
                .is_none_or(|s| s.main_count != store.logged());
        // A new conversation has no extra state.
        let blob = saved.map(|s| s.state).unwrap_or_default();
        let st = State { store, blob };
        if needs_save {
            st.save();
        }
        Ok(Self::from_state(st))
    }

    pub(super) fn from_state(st: State) -> Memory {
        // All readers and the writer share this same folder lock across engine threads.
        Memory {
            state: Arc::new(Mutex::new(st)),
            base: None,
        }
    }
}
