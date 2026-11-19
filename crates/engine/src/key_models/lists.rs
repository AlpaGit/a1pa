//! The model lists last read, kept across restarts in one small file each (absent while none was
//! read): an API key's as its provider gave it (`models.json`, `key_models`), an account's as its
//! CLI told it (`account-models.json`, `plans`). A restart starts from them, so only a connector
//! never read shows the catalog written in a1pa, the picker shows the real models as soon as the
//! window does, and a conversation on a model only its provider knows keeps what it can do from
//! its first turn (docs/STORAGE.md). Written off the caller's thread, only on a change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::saver::Saver;

pub(crate) struct Lists<T> {
    path: PathBuf,
    /// By the connector's id.
    by: Mutex<BTreeMap<String, Arc<[T]>>>,
    saver: Arc<Saver>,
}

impl<T: Serialize + DeserializeOwned + PartialEq + Clone> Lists<T> {
    /// The lists kept in `data`'s file `name`; none if the file is missing or does not read (a
    /// list is read again within minutes: losing one costs a moment of the written catalog).
    pub(crate) fn load(data: &Path, name: &str, saver: Arc<Saver>) -> Lists<T> {
        let path = data.join(name);
        let by = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<BTreeMap<String, Vec<T>>>(&b).ok())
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

    /// Connector `id`'s last list. Shared: the caller hands it on without copying it.
    pub(crate) fn get(&self, id: &str) -> Option<Arc<[T]>> {
        self.by.lock().get(id).map(Arc::clone)
    }

    /// Keeps connector `id`'s list, or forgets it (None); writes only on a change, and no file at
    /// all once no connector has one.
    pub(crate) fn set(&self, id: &str, list: Option<Arc<[T]>>) {
        let mut by = self.by.lock();
        let same = match &list {
            Some(list) => by.get(id).is_some_and(|old| old[..] == list[..]),
            None => !by.contains_key(id),
        };
        if same {
            return;
        }
        match list {
            // Owned: the map keeps the id, once per connector.
            Some(list) => drop(by.insert(id.to_string(), list)),
            None => drop(by.remove(id)),
        }
        self.write(&by);
    }

    /// Keeps `list` as connector `id`'s, unless it already is: copied only then (a list read
    /// every few minutes seldom changes, so most reads copy and write nothing).
    pub(crate) fn keep(&self, id: &str, list: &[T]) {
        let mut by = self.by.lock();
        if by.get(id).is_some_and(|old| old[..] == *list) {
            return;
        }
        // Owned: the map keeps the id and its list, once per change.
        drop(by.insert(id.to_string(), Arc::from(list)));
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

    fn write(&self, by: &BTreeMap<String, Arc<[T]>>) {
        // Owned (the path, the bytes): the saver keeps them until its lot is written.
        if by.is_empty() {
            self.saver.remove(self.path.clone());
            return;
        }
        // Borrowed: the lists as written, without a copy of them.
        let written: BTreeMap<&str, &[T]> =
            by.iter().map(|(id, l)| (id.as_str(), &l[..])).collect();
        match serde_json::to_vec(&written) {
            Ok(bytes) => self.saver.put(self.path.clone(), bytes),
            Err(e) => tracing::warn!("{}: {e}", self.path.display()),
        }
    }
}
