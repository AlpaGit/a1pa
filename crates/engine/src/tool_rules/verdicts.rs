//! What the judge said of each rule (`judge`), kept so it is asked once per change of the rules:
//! a rule judged keeps its verdict while its text and its folder's shared file are the same. Once
//! that file changed outside a1pa, each rule is judged again, in one call: one found missing may
//! be written there now in the user's own words, and one found said may have been lost from it
//! (decided 2026-11-13). a1pa's own changes to the file (rules added, taken back) keep the
//! verdicts (`moved`).
//!
//! On disk (docs/STORAGE.md): `<data>/optimize/rules.bin`, for each folder judged, the first 8
//! bytes of the SHA-256 of its path, those of its shared file's text as it was judged, the
//! number of its rules (`u16`, little-endian), then for each rule the first 8 bytes of the
//! SHA-256 of its text and its verdict (1: missing, 0: said); the whole file written again on
//! each change; absent while nothing was judged. Only the rules a folder holds now are kept. A
//! file unreadable or cut short reads as empty: its rules are judged again.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use sha2::Digest as _;

use super::ToolRule;

/// The record's name in `<data>/optimize/`.
const NAME: &str = "rules.bin";

type Key = [u8; 8];

/// One folder's verdicts: its key, its shared file's when judged, and each rule's.
struct Folder {
    key: Key,
    shared: Key,
    rules: Vec<(Key, bool)>,
}

pub(crate) struct Verdicts {
    path: PathBuf,
    /// The folders, read at the first use (None before).
    folders: Mutex<Option<Vec<Folder>>>,
}

/// What a folder's rules are, as judged: those to show (found missing), and those to judge (new,
/// or judged before its shared file changed).
pub(crate) struct Sorted {
    pub shown: Vec<ToolRule>,
    pub to_judge: Vec<ToolRule>,
}

impl Verdicts {
    pub(crate) fn new(data: &Path) -> Verdicts {
        Verdicts {
            path: data.join("optimize").join(NAME),
            folders: Mutex::new(None),
        }
    }

    /// Sorts `rules`, the rules `folder` keeps in one tool only with `shared` its shared file's
    /// text. Reads the disk at the first use: on the blocking pool.
    pub(crate) fn sort(&self, folder: &Path, shared: &str, rules: Vec<ToolRule>) -> Sorted {
        let (fk, sk) = (folder_key(folder), key(shared.as_bytes()));
        let mut folders = self.folders.lock();
        let list = folders.get_or_insert_with(|| read(&self.path));
        let known = list.iter().find(|f| f.key == fk);
        // Allocated: the rules in two lists, a few.
        let mut sorted = Sorted {
            shown: Vec::new(),
            to_judge: Vec::new(),
        };
        for rule in rules {
            let rk = key(rule.text.as_bytes());
            let verdict = known.and_then(|f| f.rules.iter().find(|(k, _)| *k == rk));
            let same = known.is_some_and(|f| f.shared == sk);
            match verdict {
                Some((_, false)) if same => {}
                Some((_, true)) if same => sorted.shown.push(rule),
                _ => sorted.to_judge.push(rule),
            }
        }
        sorted
    }

    /// Keeps the verdicts `judged` (each rule, and whether it is missing) for `folder`, whose
    /// shared file was `shared` and whose rules are now `held` (the others' verdicts go). Writes
    /// the disk: on the blocking pool.
    pub(crate) fn keep(
        &self,
        folder: &Path,
        shared: &str,
        held: &[ToolRule],
        judged: &[(ToolRule, bool)],
    ) {
        let (fk, sk) = (folder_key(folder), key(shared.as_bytes()));
        let mut folders = self.folders.lock();
        let list = folders.get_or_insert_with(|| read(&self.path));
        let before = list.iter().position(|f| f.key == fk);
        // Allocated: the folder's verdicts anew, a few.
        let rules: Vec<(Key, bool)> = held
            .iter()
            .filter_map(|r| {
                let rk = key(r.text.as_bytes());
                let now = judged
                    .iter()
                    .find(|(j, _)| j.text == r.text)
                    .map(|(_, missing)| *missing);
                let was = before.and_then(|i| list[i].rules.iter().find(|(k, _)| *k == rk));
                now.or(was.map(|(_, m)| *m)).map(|m| (rk, m))
            })
            .collect();
        let entry = Folder {
            key: fk,
            shared: sk,
            rules,
        };
        match before {
            Some(i) => list[i] = entry,
            None => list.push(entry),
        }
        write(&self.path, list);
    }
}

impl Verdicts {
    /// a1pa changed `folder`'s shared file from `from` to `to` (rules added, or taken back): the
    /// verdicts given against `from` stand against `to`. Writes the disk: on the blocking pool.
    pub(crate) fn moved(&self, folder: &Path, from: &str, to: &str) {
        let fk = folder_key(folder);
        let mut folders = self.folders.lock();
        let list = folders.get_or_insert_with(|| read(&self.path));
        if let Some(f) = list.iter_mut().find(|f| f.key == fk)
            && f.shared == key(from.as_bytes())
        {
            f.shared = key(to.as_bytes());
            write(&self.path, list);
        }
    }
}

/// A folder's key: its path, without case on Windows, whose names ignore it.
fn folder_key(folder: &Path) -> Key {
    // Allocated: the path folded, once per look.
    let path = folder.to_string_lossy();
    match cfg!(windows) {
        true => key(path.to_lowercase().as_bytes()),
        false => key(path.as_bytes()),
    }
}

/// The first 8 bytes of the SHA-256 of `bytes`.
fn key(bytes: &[u8]) -> Key {
    let digest = sha2::Sha256::digest(bytes);
    let mut k = [0u8; 8];
    k.copy_from_slice(&digest[..8]);
    k
}

fn read(path: &Path) -> Vec<Folder> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    parse(&bytes).unwrap_or_default()
}

/// The folders of a record; None: cut short or of another shape.
fn parse(mut bytes: &[u8]) -> Option<Vec<Folder>> {
    let mut take = |n: usize| -> Option<&[u8]> {
        let (head, rest) = (bytes.get(..n)?, bytes.get(n..)?);
        bytes = rest;
        Some(head)
    };
    // Allocated: the folders read, a few.
    let mut out = Vec::new();
    loop {
        let Some(k) = take(8) else {
            return Some(out);
        };
        let key: Key = k.try_into().ok()?;
        let shared: Key = take(8)?.try_into().ok()?;
        let n = u16::from_le_bytes(take(2)?.try_into().ok()?);
        let mut rules = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            let rk: Key = take(8)?.try_into().ok()?;
            let missing = take(1)?[0] == 1;
            rules.push((rk, missing));
        }
        out.push(Folder { key, shared, rules });
    }
}

/// The record written whole; a failure is said in the log, the verdicts stay in memory (the next
/// start judges those rules again).
fn write(path: &Path, list: &[Folder]) {
    // Allocated: the file's bytes, once per change.
    let mut bytes = Vec::new();
    for f in list {
        bytes.extend_from_slice(&f.key);
        bytes.extend_from_slice(&f.shared);
        // A folder keeps its rules' first 65 535 verdicts: no memory holds that many.
        let n = u16::try_from(f.rules.len()).unwrap_or(u16::MAX);
        bytes.extend_from_slice(&n.to_le_bytes());
        for (k, missing) in f.rules.iter().take(usize::from(n)) {
            bytes.extend_from_slice(k);
            bytes.push(u8::from(*missing));
        }
    }
    let done = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::saver::write_atomic(path, &bytes));
    if let Err(e) = done {
        tracing::warn!("tool rules: the verdicts were not written: {e}");
    }
}
