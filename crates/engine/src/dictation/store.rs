//! The speech models' files on this machine: in its own data folder (never roamed), fetched on the
//! user's gesture only, from the revision the catalog pins, checked by size and SHA-256 as they
//! come (a file that is not the pinned one is never kept), taken away on the user's gesture.

use std::path::{Path, PathBuf};

use super::catalog::Model;

/// Progress is told this often, in bytes.
const STEP: u64 = 4 << 20;

/// Where the models are kept.
pub fn dir(data: &Path) -> PathBuf {
    crate::own_git::place(data).join("speech")
}

/// Where model `m` is kept.
pub fn file(data: &Path, m: &Model) -> PathBuf {
    dir(data).join(&m.file)
}

/// Whether model `m` is here, whole: only a checked file is ever named so.
pub fn here(data: &Path, m: &Model) -> bool {
    std::fs::metadata(file(data, m)).is_ok_and(|md| md.len() == m.size)
}

/// Why a fetch failed.
#[derive(Clone, Debug, PartialEq)]
pub enum FetchError {
    /// The network, in its words.
    Network(String),
    /// What came is not the pinned file.
    Fingerprint,
    /// The disk, in the system's words.
    Disk(String),
    /// Stopped (the user, or the app leaving).
    Stopped,
}

/// Where a model's file is read from: the network outside the tests.
pub trait Source: Send + Sync {
    /// Reads `url`, handing each piece to `each` (an Err from it ends the read).
    fn get<'a>(
        &'a self,
        url: &'a str,
        each: &'a mut (dyn FnMut(&[u8]) -> Result<(), String> + Send),
    ) -> futures::future::BoxFuture<'a, Result<(), String>>;
}

/// The network, through the connectors' reader.
pub struct Web;

impl Source for Web {
    fn get<'a>(
        &'a self,
        url: &'a str,
        each: &'a mut (dyn FnMut(&[u8]) -> Result<(), String> + Send),
    ) -> futures::future::BoxFuture<'a, Result<(), String>> {
        use futures::FutureExt;
        alpaa_connectors::fetch_each(url, move |chunk, _| each(chunk)).boxed()
    }
}

/// A download for the scenarios: a megabyte, then nothing more, ever (its progress shows).
pub struct Slow;

impl Source for Slow {
    fn get<'a>(
        &'a self,
        _: &'a str,
        each: &'a mut (dyn FnMut(&[u8]) -> Result<(), String> + Send),
    ) -> futures::future::BoxFuture<'a, Result<(), String>> {
        use futures::FutureExt;
        async move {
            // Allocated: the megabyte handed over, once.
            each(&vec![0; 1 << 20])?;
            futures::future::pending::<()>().await;
            Ok(())
        }
        .boxed()
    }
}

/// Fetches model `m` from `source`, telling the bytes got so far to `told`; `stop` ends it. Its
/// file goes in place only once whole and checked; a partial file is deleted, whatever stopped
/// it.
pub async fn fetch(
    data: &Path,
    m: &Model,
    source: &dyn Source,
    mut told: impl FnMut(u64) + Send,
    stop: impl Fn() -> bool + Send + Sync,
) -> Result<(), FetchError> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    /// Deletes the partial file unless it was renamed into place.
    struct Part(PathBuf, bool);
    impl Drop for Part {
        fn drop(&mut self) {
            if !self.1 {
                let _ = std::fs::remove_file(&self.0);
            }
        }
    }
    let disk = |e: std::io::Error| FetchError::Disk(e.to_string());
    std::fs::create_dir_all(dir(data)).map_err(disk)?;
    let target = file(data, m);
    // Owned: the partial file's path, beside the model's, this process's own: two front ends
    // fetching one model at once never write the same file.
    let mut part = Part(
        target.with_extension(format!("gguf.{}.part", std::process::id())),
        false,
    );
    let out = std::fs::File::create(&part.0).map_err(disk)?;
    // Allocated: one buffer for the whole fetch, so the disk is written in large pieces.
    let mut out = std::io::BufWriter::with_capacity(STEP as usize, out);
    let mut hash = Sha256::new();
    let (mut got, mut said) = (0u64, 0u64);
    let mut over = false;
    let mut stopped = false;
    // The disk's words when a write failed: a disk's failure, not the network's.
    let mut unwritten = None;
    told(0);
    // Owned: the address, made from the catalog's entry.
    let url = m.url();
    let mut each = |chunk: &[u8]| {
        if stop() {
            stopped = true;
            // Allocated: the words of a stop nobody reads.
            return Err("stopped".into());
        }
        got += chunk.len() as u64;
        if got > m.size {
            over = true;
            return Err(String::new());
        }
        hash.update(chunk);
        if let Err(e) = out.write_all(chunk) {
            // Owned: the system's words, said once the fetch ends.
            unwritten = Some(e.to_string());
            return Err(String::new());
        }
        if got - said >= STEP || got == m.size {
            said = got;
            told(got);
        }
        Ok(())
    };
    // A stop is heard within half a second, even while the network says nothing.
    let quiet_stop = async {
        while !stop() {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    };
    let fetched = tokio::select! {
        got = source.get(&url, &mut each) => got,
        () = quiet_stop => return Err(FetchError::Stopped),
    };
    if stopped {
        return Err(FetchError::Stopped);
    }
    if let Some(e) = unwritten {
        return Err(FetchError::Disk(e));
    }
    if over {
        return Err(FetchError::Fingerprint);
    }
    fetched.map_err(FetchError::Network)?;
    out.into_inner().map_err(|e| disk(e.into_error()))?;
    if got != m.size || !crate::own_git::same_digest(&hash.finalize(), &m.sha256) {
        return Err(FetchError::Fingerprint);
    }
    match std::fs::rename(&part.0, &target) {
        Ok(()) => part.1 = true,
        // Another front end's fetch of it ended first, and its file may be in use: this one,
        // the same, goes.
        Err(_) if std::fs::metadata(&target).is_ok_and(|t| t.len() == m.size) => {}
        Err(e) => return Err(disk(e)),
    }
    Ok(())
}

/// Takes away what fetches stopped by a killed app left (a partial file is never read).
pub fn clean(data: &Path) {
    let Ok(list) = std::fs::read_dir(dir(data)) else {
        return;
    };
    // A part written to lately may be another front end's fetch under way (the window's, while
    // a terminal starts): it is left.
    let stale = |entry: &std::fs::DirEntry| {
        entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|e| e > STALE_PART))
    };
    for entry in list.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "part")
            && stale(&entry)
            && let Err(e) = std::fs::remove_file(&path)
        {
            tracing::warn!("dictation: a partial model was not removed: {e}");
        }
    }
}

/// A part of a model's file left alone this long is no fetch's any more.
const STALE_PART: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The waits before fetching again after the network failed: three tries in all.
const AGAIN: [std::time::Duration; 2] = [
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(10),
];

/// `fetch`, tried again after a failure of the network (every blocker repairs itself), from the
/// start: the parts already checked are not kept.
pub async fn fetch_again(
    data: &Path,
    m: &Model,
    source: &dyn Source,
    mut told: impl FnMut(u64) + Send,
    stop: impl Fn() -> bool + Send + Sync,
) -> Result<(), FetchError> {
    let mut waits = AGAIN.iter();
    loop {
        match fetch(data, m, source, &mut told, &stop).await {
            Err(FetchError::Network(e)) => {
                let Some(wait) = waits.next() else {
                    return Err(FetchError::Network(e));
                };
                tracing::warn!("dictation: {} fetched again after: {e}", m.id);
                tokio::time::sleep(*wait).await;
                if stop() {
                    return Err(FetchError::Stopped);
                }
            }
            done => return done,
        }
    }
}

pub fn remove(data: &Path, m: &Model) -> std::io::Result<()> {
    match std::fs::remove_file(file(data, m)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
