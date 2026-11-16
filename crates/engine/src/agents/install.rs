//! A registry agent's program (`registry::Start::Program`), fetched once into a1pa's data folder:
//! the archive written beside its place, checked against the SHA-256 the registry gives (a
//! mismatch keeps nothing), unpacked by what its first bytes say it is (zip, tar.gz, or the
//! program itself), then moved into place whole, so a place that exists holds a whole program.
//! One fetch per place at a time: a second one waits, then finds it there. Entries that would
//! land outside it are skipped.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;

use super::registry::{Listed, Start, home};
use crate::servers::Unfetched;

mod stage;
pub(crate) use stage::Stage;

/// The places being fetched now, each with the lock its fetch holds.
fn places() -> &'static Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>> {
    static PLACES: OnceLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    PLACES.get_or_init(Mutex::default)
}

/// Where program `cmd` (the registry's, `/` between its parts) is under `place`.
pub(crate) fn program_in(place: &Path, cmd: &str) -> PathBuf {
    cmd.split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .fold(place.to_path_buf(), |at, part| at.join(part))
}

/// Fetches, checks and unpacks `l`'s program under `data`, unless it is there already; its path.
/// `progress` hears how much of the archive came, in hundredths, each time that changes (only
/// when the server tells its length), then `None` while it is unpacked.
pub(crate) async fn install(
    data: &Path,
    l: &Listed,
    mut progress: impl FnMut(Option<u8>),
) -> Result<PathBuf, Unfetched> {
    let Start::Program {
        archive,
        sha256,
        cmd,
        ..
    } = &l.start
    else {
        return Err(Unfetched::NotListed);
    };
    let place = home(data, l);
    let program = program_in(&place, cmd);
    // Shared: the lock of this place, held by whoever fetches it.
    let lock = Arc::clone(places().lock().entry(place.clone()).or_default());
    let _held = lock.lock().await;
    if program.is_file() {
        return Ok(program);
    }
    let disk = |e: io::Error| Unfetched::Disk(e.to_string());
    let stage = stage_of(&place);
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(disk)?;
    let file = stage.join("archive");
    // Written as it comes and hashed on the way: an archive may weigh gigabytes. Only this
    // fetch writes here (`places`), so the bytes hashed are the bytes unpacked.
    let mut out = io::BufWriter::new(fs::File::create(&file).map_err(disk)?);
    let mut hash = <sha2::Sha256 as sha2::Digest>::new();
    let (mut got, mut said) = (0u64, None);
    let fetched = alpaa_connectors::fetch_each(archive, |chunk, told| {
        sha2::Digest::update(&mut hash, chunk);
        got += chunk.len() as u64;
        if let Some(told) = told.filter(|t| *t > 0) {
            let now = (got.min(told) * 100 / told) as u8;
            if said != Some(now) {
                said = Some(now);
                progress(Some(now));
            }
        }
        io::Write::write_all(&mut out, chunk).map_err(|e| e.to_string())
    })
    .await;
    let flushed = io::Write::flush(&mut out);
    drop(out);
    if let Err(why) = fetched {
        let _ = fs::remove_dir_all(&stage);
        return Err(Unfetched::Network(why));
    }
    flushed.map_err(disk)?;
    if !crate::own_git::same_digest(&sha2::Digest::finalize(hash), sha256) {
        let _ = fs::remove_dir_all(&stage);
        return Err(Unfetched::Digest);
    }
    progress(None);
    // Unpacked off the runtime's threads: a large archive takes a while.
    let unpacked = stage.join("unpacked");
    let (from, into, name) = (file, unpacked.clone(), program_in(Path::new(""), cmd));
    let done = tokio::task::spawn_blocking(move || unpack(&from, &into, &name)).await;
    match done {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(Unfetched::Disk(e.to_string()));
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(Unfetched::Disk(e.to_string()));
        }
    }
    // Checked before it takes its place: a place that exists holds a whole program.
    if !program_in(&unpacked, cmd).is_file() {
        let _ = fs::remove_dir_all(&stage);
        return Err(Unfetched::NoProgram);
    }
    let _ = fs::remove_dir_all(&place);
    fs::rename(&unpacked, &place).map_err(disk)?;
    let _ = fs::remove_dir_all(&stage);
    executable(&program);
    Ok(program)
}

/// Where a place's fetch is staged: beside it, under a name of its own for this fetch.
fn stage_of(place: &Path) -> PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = place.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".part-{}-{n}", std::process::id()));
    place.with_file_name(name)
}

/// Whether a folder of `agents/` is a fetch's stage (what an interrupted one leaves).
pub(crate) fn is_stage(name: &str) -> bool {
    name.contains(".part-")
}

/// Unpacks archive `from` into `into` by what its first bytes say: a tar.gz, a zip, else the
/// program itself (`name`, its path under `into`).
pub(crate) fn unpack(from: &Path, into: &Path, name: &Path) -> io::Result<()> {
    fs::create_dir_all(into)?;
    let mut magic = [0u8; 2];
    let read = fs::File::open(from)?.read(&mut magic)?;
    match &magic[..read] {
        [0x1f, 0x8b] => {
            let gz = flate2::read::GzDecoder::new(io::BufReader::new(fs::File::open(from)?));
            untar(gz, into)
        }
        b"PK" => unzip(from, into),
        _ => {
            let at = into.join(name);
            if let Some(dir) = at.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::copy(from, &at).map(|_| ())
        }
    }
}

fn unzip(from: &Path, into: &Path) -> io::Result<()> {
    for entry in crate::import::zip::entries(from)? {
        let Some(at) = inside(into, &entry.name) else {
            continue;
        };
        if entry.name.ends_with('/') {
            fs::create_dir_all(&at)?;
            continue;
        }
        if let Some(dir) = at.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut out = fs::File::create(&at)?;
        io::copy(&mut crate::import::zip::open(from, &entry)?, &mut out)?;
        // A zip read here keeps no Unix mode: a program's bundle may run any of its files.
        executable(&at);
    }
    Ok(())
}

/// Where entry `name` lands under `root`; None: it would land outside (an absolute path, `..`).
fn inside(root: &Path, name: &str) -> Option<PathBuf> {
    let rel = Path::new(name);
    let normal = rel
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    (normal && !name.is_empty()).then(|| root.join(rel))
}

/// The `path` of a pax header's records (`<length> path=<name>\n`), when it gives one.
fn pax_path(records: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(records);
    text.lines().find_map(|r| {
        let (_, kv) = r.split_once(' ')?;
        kv.strip_prefix("path=").map(str::to_string)
    })
}

/// Unpacks a tar stream: files with their mode, folders, links that stay inside; a long name
/// (GNU `L`, or a pax `path`) names the entry after it; the rest is skipped.
fn untar(mut r: impl Read, into: &Path) -> io::Result<()> {
    let mut head = [0u8; 512];
    let mut long: Option<String> = None;
    loop {
        if r.read_exact(&mut head).is_err() || head.iter().all(|b| *b == 0) {
            return Ok(());
        }
        let field = |a: usize, b: usize| {
            let f = &head[a..b];
            let end = f.iter().position(|c| *c == 0).unwrap_or(f.len());
            String::from_utf8_lossy(&f[..end]).into_owned()
        };
        let size = u64::from_str_radix(field(124, 136).trim(), 8).unwrap_or(0);
        let mode = u32::from_str_radix(field(100, 108).trim(), 8).unwrap_or(0o644);
        let kind = head[156];
        let mut name = match long.take() {
            Some(n) => n,
            None => match field(345, 500) {
                p if p.is_empty() => field(0, 100),
                p => format!("{p}/{}", field(0, 100)),
            },
        };
        let padded = size.div_ceil(512) * 512;
        let mut data = (&mut r).take(padded);
        match kind {
            b'L' | b'x' => {
                // Allocated: the long name, read once for the entry after it.
                let mut buf = Vec::new();
                data.read_to_end(&mut buf)?;
                buf.truncate(size as usize);
                long = match kind {
                    b'x' => pax_path(&buf),
                    _ => {
                        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
                        Some(String::from_utf8_lossy(&buf[..end]).into_owned())
                    }
                };
                continue;
            }
            b'0' | 0 | b'5' => {
                if kind == b'5' && !name.ends_with('/') {
                    name.push('/');
                }
                if let Some(at) = inside(into, &name) {
                    if kind == b'5' {
                        fs::create_dir_all(&at)?;
                    } else {
                        if let Some(dir) = at.parent() {
                            fs::create_dir_all(dir)?;
                        }
                        let mut out = fs::File::create(&at)?;
                        io::copy(&mut (&mut data).take(size), &mut out)?;
                        if mode & 0o111 != 0 {
                            executable(&at);
                        }
                    }
                }
            }
            b'2' => link(into, &name, &field(157, 257)),
            _ => {}
        }
        // What is left of its data and padding.
        io::copy(&mut data, &mut io::sink())?;
    }
}

/// A symbolic link of the archive's, made only where it points inside the program's folder
/// (Unix; Windows asks for rights to make one, and the programs it gets carry none).
fn link(root: &Path, name: &str, target: &str) {
    let Some(at) = inside(root, name) else {
        return;
    };
    let base = Path::new(name).parent().unwrap_or(Path::new(""));
    let mut depth = base.components().count();
    for c in Path::new(target).components() {
        match c {
            Component::ParentDir if depth == 0 => return,
            Component::ParentDir => depth -= 1,
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            _ => return,
        }
    }
    #[cfg(unix)]
    {
        if let Some(dir) = at.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = std::os::unix::fs::symlink(target, &at);
    }
    #[cfg(not(unix))]
    let _ = at;
}

/// Lets a file run (Unix: its mode; elsewhere, nothing to do).
fn executable(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(file, fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = file;
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A tar entry's header and data, as `tar` writes them.
    fn entry(name: &str, kind: u8, data: &[u8]) -> Vec<u8> {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..108].copy_from_slice(b"0000755\0");
        let size = format!("{:011o}\0", data.len());
        h[124..136].copy_from_slice(size.as_bytes());
        h[156] = kind;
        let mut out = h.to_vec();
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
        out
    }

    /// Files, folders and a long name (GNU, then pax) land where they say; an entry that climbs
    /// out is skipped.
    #[test]
    fn a_tar_is_unpacked_inside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("bin/{}", "a".repeat(120));
        let mut tar = entry("bin/", b'5', b"");
        tar.extend(entry("bin/agent", b'0', b"#!/bin/sh\n"));
        tar.extend(entry("././@LongLink", b'L', format!("{long}\0").as_bytes()));
        tar.extend(entry("ignored", b'0', b"long"));
        tar.extend(entry("pax", b'x', b"30 path=bin/named-by-pax.txt\n"));
        tar.extend(entry("short", b'0', b"pax"));
        tar.extend(entry("../out", b'0', b"no"));
        tar.extend([0u8; 1024]);
        untar(&tar[..], dir.path()).unwrap();
        assert_eq!(
            fs::read(dir.path().join("bin/agent")).unwrap(),
            b"#!/bin/sh\n"
        );
        assert_eq!(fs::read(dir.path().join(&long)).unwrap(), b"long");
        assert_eq!(
            fs::read(dir.path().join("bin/named-by-pax.txt")).unwrap(),
            b"pax"
        );
        assert!(!dir.path().parent().unwrap().join("out").exists());
        assert!(inside(dir.path(), "/etc/x").is_none());
    }

    /// A server on this machine answering the bodies `make` gives for its address, by the end of
    /// the path asked, and counting the requests it gets.
    pub(crate) async fn serving(
        make: impl FnOnce(&str) -> Vec<(&'static str, Vec<u8>)>,
    ) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::Ordering;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let bodies = make(&url);
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = asked.split_whitespace().nth(1).unwrap_or("").to_string();
                let body = bodies
                    .iter()
                    .find(|(end, _)| path.ends_with(end))
                    .map(|(_, b)| b.clone())
                    .unwrap_or_default();
                let head = format!(
                    "HTTP/1.1 200 OK{0}content-length: {1}{0}connection: close{0}{0}",
                    "\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        (url, asked)
    }

    fn listed(archive: String, sha256: String, cmd: &str) -> Listed {
        Listed {
            id: "amp-acp".into(),
            name: "Amp".into(),
            version: "0.12.0".into(),
            about: None,
            start: Start::Program {
                archive,
                sha256,
                cmd: cmd.into(),
                args: Vec::new(),
                env: Vec::new(),
            },
        }
    }

    pub(crate) fn digest(bytes: &[u8]) -> String {
        let hash = <sha2::Sha256 as sha2::Digest>::digest(bytes);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A program served on this machine is fetched, checked, unpacked in its place and found
    /// there next time without a fetch; a zip, a tar.gz and a bare program alike, each told by
    /// its first bytes.
    #[tokio::test]
    async fn a_program_is_fetched_checked_and_unpacked_once() {
        let data = tempfile::tempdir().unwrap();
        let zip = data.path().join("amp.zip");
        crate::import::tests::zip(&zip, &[("bin/", b""), ("bin/amp-acp.exe", b"MZ agent")]);
        let bytes = fs::read(&zip).unwrap();
        let mut tar = entry("amp-acp", b'0', b"#!/bin/sh\n");
        tar.extend([0u8; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        io::Write::write_all(&mut gz, &tar).unwrap();
        let tgz = gz.finish().unwrap();
        let (zip_sum, tgz_sum) = (digest(&bytes), digest(&tgz));
        let (url, asked) = serving(|_| {
            vec![
                ("/a.zip", bytes),
                ("/a.tgz?x=1", tgz),
                ("/bare", b"MZ bare".to_vec()),
            ]
        })
        .await;
        let l = listed(format!("{url}/a.zip"), zip_sum, "bin/amp-acp.exe");
        let mut heard = Vec::new();
        let at = install(data.path(), &l, |p| heard.push(p)).await.unwrap();
        assert_eq!(heard.last(), Some(&None), "unpacking, once all came");
        assert!(heard.contains(&Some(100)));
        assert_eq!(at, home(data.path(), &l).join("bin").join("amp-acp.exe"));
        assert_eq!(fs::read(&at).unwrap(), b"MZ agent");
        let parent = home(data.path(), &l).parent().unwrap().to_path_buf();
        let left: Vec<_> = fs::read_dir(&parent).unwrap().collect();
        assert_eq!(left.len(), 1, "no stage left beside");
        assert_eq!(install(data.path(), &l, |_| {}).await.unwrap(), at);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);

        let mut l = listed(format!("{url}/a.tgz?x=1"), tgz_sum, "./amp-acp");
        l.version = "0.13.0".into();
        let at = install(data.path(), &l, |_| {}).await.unwrap();
        assert_eq!(fs::read(&at).unwrap(), b"#!/bin/sh\n");

        let mut l = listed(format!("{url}/bare"), digest(b"MZ bare"), "amp-acp.exe");
        l.version = "0.14.0".into();
        let at = install(data.path(), &l, |_| {}).await.unwrap();
        assert_eq!(fs::read(&at).unwrap(), b"MZ bare");
    }

    /// An archive that is not the one named (its digest differs), or that holds no such program,
    /// leaves nothing in place, and says why.
    #[tokio::test]
    async fn a_wrong_archive_keeps_nothing() {
        let data = tempfile::tempdir().unwrap();
        let zip = data.path().join("amp.zip");
        crate::import::tests::zip(&zip, &[("other.exe", b"MZ")]);
        let bytes = fs::read(&zip).unwrap();
        let sum = digest(&bytes);
        let (url, _) = serving(|_| vec![("/a.zip", bytes)]).await;
        let l = listed(format!("{url}/a.zip"), "00".repeat(32), "amp-acp.exe");
        assert_eq!(
            install(data.path(), &l, |_| {}).await,
            Err(Unfetched::Digest)
        );
        let l = listed(format!("{url}/a.zip"), sum, "amp-acp.exe");
        assert_eq!(
            install(data.path(), &l, |_| {}).await,
            Err(Unfetched::NoProgram)
        );
        assert!(!home(data.path(), &l).exists());
        let parent = home(data.path(), &l).parent().unwrap().to_path_buf();
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 0, "no stage left");
    }
}
