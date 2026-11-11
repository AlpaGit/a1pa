//! The lists the keys' providers last gave, kept across restarts in `models.json` (one small file
//! for every key, absent while none was read): a restart starts from them, so only a key never
//! read shows the catalog written in a1pa, and a conversation on a model only its provider knows
//! keeps what it can do from its first turn (docs/STORAGE.md). Written off the caller's thread,
//! only on a change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_connectors::ListedModel;
use parking_lot::Mutex;

use crate::saver::Saver;

pub(crate) struct Lists {
    path: PathBuf,
    /// By the key's connector id.
    by: Mutex<BTreeMap<String, Arc<[ListedModel]>>>,
    saver: Arc<Saver>,
}

impl Lists {
    /// The lists kept in `data`; none if the file is missing or does not read (a list is read
    /// again within minutes: losing one costs a moment of the written catalog).
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> Lists {
        let path = data.join("models.json");
        let by = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<BTreeMap<String, Vec<ListedModel>>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|(id, list)| (id, Arc::from(list)))
            .collect();
        Lists {
            path,
            by: Mutex::new(by),
            saver,
        }
    }

    /// Key `id`'s last list. Shared: the caller hands it on without copying it.
    pub(crate) fn get(&self, id: &str) -> Option<Arc<[ListedModel]>> {
        self.by.lock().get(id).map(Arc::clone)
    }

    /// Keeps key `id`'s list, or forgets it (None); writes only on a change, and no file at all
    /// once no key has one.
    pub(crate) fn set(&self, id: &str, list: Option<Arc<[ListedModel]>>) {
        let mut by = self.by.lock();
        let same = match &list {
            Some(list) => by.get(id).is_some_and(|old| old[..] == list[..]),
            None => !by.contains_key(id),
        };
        if same {
            return;
        }
        match list {
            // Owned: the map keeps the id, once per key.
            Some(list) => drop(by.insert(id.to_string(), list)),
            None => drop(by.remove(id)),
        }
        self.write(&by);
    }

    /// Forgets the lists of every connector `keep` does not name (removed while a1pa was closed).
    pub(crate) fn keep_only(&self, keep: impl Fn(&str) -> bool) {
        let mut by = self.by.lock();
        let before = by.len();
        by.retain(|id, _| keep(id));
        if by.len() != before {
            self.write(&by);
        }
    }

    fn write(&self, by: &BTreeMap<String, Arc<[ListedModel]>>) {
        // Owned (the path, the bytes): the saver keeps them until its lot is written.
        if by.is_empty() {
            self.saver.remove(self.path.clone());
            return;
        }
        // Borrowed: the lists as written, without a copy of them.
        let written: BTreeMap<&str, &[ListedModel]> =
            by.iter().map(|(id, l)| (id.as_str(), &l[..])).collect();
        match serde_json::to_vec(&written) {
            Ok(bytes) => self.saver.put(self.path.clone(), bytes),
            Err(e) => tracing::warn!("models.json: {e}"),
        }
    }
}
