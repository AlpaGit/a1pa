//! Files joined to the user's messages (docs/STORAGE.md §3.6): one store for every conversation
//! and branch, addressed by content, so an image pasted ten times is kept once. The original is
//! kept byte for byte; what a model gets (a smaller copy, a note) is made from it at each call.
//!
//! A file waits in its conversation's draft (`Meta::files`) until it is sent: a crash loses none.
//! Sent, an image is referenced by its id from the message in the journal; a text file goes into
//! the message's text, whole; any other file (a PDF, an archive) is named there, with where it is
//! kept from a1pa's data folder (`Store::link`).

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A file joined to a message not sent yet: its id in the store (32 hex digits, the first 128
/// bits of its SHA-256) and the name it came with. Written as `[id, name]`.
// Clone: a front end shows the list it hands the engine, and the engine keeps it in the meta.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "(String, String)", into = "(String, String)")]
pub struct Attachment {
    pub id: String,
    pub name: String,
}

impl From<(String, String)> for Attachment {
    fn from((id, name): (String, String)) -> Attachment {
        Attachment { id, name }
    }
}

impl From<Attachment> for (String, String) {
    fn from(a: Attachment) -> (String, String) {
        (a.id, a.name)
    }
}

/// A file's bytes as they travel to and from a front end of the host: base64 in JSON, shared
/// bytes in this process.
// Clone: shared bytes, a pointer copied.
#[derive(Clone, PartialEq, Eq)]
pub struct Bytes(pub Arc<[u8]>);

/// Its length only: a command is logged now and then, and an image's bytes would flood the log.
impl std::fmt::Debug for Bytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bytes({} bytes)", self.0.len())
    }
}

impl Serialize for Bytes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // Allocated: JSON holds text, the bytes go as base64.
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Bytes, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        base64::engine::general_purpose::STANDARD
            .decode(text.as_bytes())
            .map(|b| Bytes(Arc::from(b)))
            .map_err(serde::de::Error::custom)
    }
}

/// What a file is, read in its bytes (a name can lie; an API refuses a type that does not match
/// the bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// An image, and its media type.
    Image(&'static str),
    Pdf,
    /// UTF-8 text: it goes into the message.
    Text,
    /// Anything else: named in the message, with where it is kept.
    Other,
}

/// How much of a file is looked at to tell text from binary.
pub const SNIFF: usize = 8 * 1024;

pub fn sort(bytes: &[u8]) -> Sort {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Sort::Image("image/png")
    } else if starts(b"\xff\xd8\xff") {
        Sort::Image("image/jpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Sort::Image("image/gif")
    } else if bytes.len() >= 12 && starts(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Sort::Image("image/webp")
    // Its reserved bytes are zeros: a text that starts with "BM" (a selection, a note) has no
    // NUL in it.
    } else if starts(b"BM") && bytes.len() > 26 && bytes[6..10] == [0; 4] {
        Sort::Image("image/bmp")
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        Sort::Image("image/tiff")
    } else if starts(b"%PDF-") {
        Sort::Pdf
    } else if is_text(bytes) {
        Sort::Text
    } else {
        Sort::Other
    }
}

/// UTF-8 without a NUL in its first `SNIFF` bytes (a character cut at the end of them counts).
fn is_text(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(SNIFF)];
    if head.contains(&0) {
        return false;
    }
    match std::str::from_utf8(head) {
        Ok(_) => true,
        // Only a character cut by the end of the sample: the rest is text.
        Err(e) => head.len() == SNIFF && e.error_len().is_none(),
    }
}

/// A name for a file fetched from `url`: the last part of its path when it has one, else one
/// from its type.
pub fn name_from_url(url: &str, bytes: &[u8]) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit('/').next().unwrap_or("");
    if last.contains('.') && !path.ends_with("//") && last.len() <= 120 {
        // Allocated: the attachment owns its name.
        return last.to_string();
    }
    match sort(bytes) {
        Sort::Image(mime) => format!("image.{}", ext_of_mime(mime)),
        Sort::Pdf => "file.pdf".into(),
        Sort::Text => "file.txt".into(),
        Sort::Other => "file".into(),
    }
}

/// The image at `url` (an image of a copied page), fetched on the user's gesture, and the name it
/// is joined under; None: it could not be had, or it is no image (a page that answered with an
/// error, said in the log). It waits for the network on the caller's thread, in a runtime of its
/// own: a front end that is no host has no engine to run it.
pub fn fetch(url: &str) -> Option<(String, Vec<u8>)> {
    let got = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
        .and_then(|rt| rt.block_on(alpaa_connectors::fetch(url)));
    let bytes = match got {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("fetching a pasted image: {e}");
            return None;
        }
    };
    if !matches!(sort(&bytes), Sort::Image(_)) {
        tracing::warn!("fetching a pasted image: the address answered with no image");
        return None;
    }
    Some((name_from_url(url, &bytes), bytes))
}

/// Where the system's save dialog opens for a file the user keeps (an image of a message): their
/// downloads folder, else their home; None: neither is known (the dialog picks).
pub fn save_folder() -> Option<std::path::PathBuf> {
    // Owned: the dialog takes a path that outlives the system's lookup.
    directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(std::path::Path::to_path_buf))
        .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()))
}

/// The usual extension of an image type.
pub fn ext_of_mime(mime: &str) -> &str {
    match mime {
        "image/jpeg" => "jpg",
        m => m.strip_prefix("image/").unwrap_or("png"),
    }
}

/// The store's id of `bytes`: the first 128 bits of their SHA-256.
pub fn id_of(bytes: &[u8]) -> [u8; 16] {
    let hash = Sha256::digest(bytes);
    let mut id = [0; 16];
    id.copy_from_slice(&hash[..16]);
    id
}

pub fn hex(id: &[u8; 16]) -> String {
    use std::fmt::Write;
    // Allocated: an id written out, 32 characters.
    let mut out = String::with_capacity(32);
    for b in id {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Where a file a message names (`files/<id>.png`, from data folder `data`) is on this machine;
/// a path already of the machine's (an older journal's) as it is. Allocated: a path, for an
/// interface that opens it.
pub fn on_machine(data: &std::path::Path, named: &str) -> std::path::PathBuf {
    match named.strip_prefix(SHOWN) {
        Some(rest) => data.join("files").join(rest),
        None => std::path::PathBuf::from(named),
    }
}

/// An id written out, read back; None: not 32 hex digits.
pub fn parse(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 {
        return None;
    }
    let mut id = [0; 16];
    for (k, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * k..2 * k + 2)?, 16).ok()?;
    }
    Some(id)
}

/// The store: one file per content, in `<data>/files`. A file nothing names any more (a
/// conversation deleted for good, one taken out of a draft before it was sent) goes once a day
/// has passed since it was last kept (`purge::sweep`).
// Clone: a folder's path, handed to a turn's tools to read what a zoom opens.
#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(data: &std::path::Path) -> Store {
        Store {
            dir: data.join("files"),
        }
    }

    /// The folder the files are kept in.
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Where the file of id `hex` is kept (it may not exist).
    pub fn path(&self, hex: &str) -> PathBuf {
        self.dir.join(hex)
    }

    /// Keeps the file at `scratch`, in the store's own folder and already written to the disk,
    /// under `id` (the first 128 bits of its SHA-256): a rename; the same content already kept, it
    /// goes. Answers its id.
    pub fn adopt(&self, scratch: &std::path::Path, id: &[u8; 16]) -> io::Result<String> {
        let id = hex(id);
        let path = self.path(&id);
        if path.exists() {
            std::fs::remove_file(scratch)?;
            touch(&path);
            return Ok(id);
        }
        match std::fs::rename(scratch, &path) {
            Ok(()) => Ok(id),
            // Another writer kept it first: the same bytes.
            Err(_) if path.exists() => {
                let _ = std::fs::remove_file(scratch);
                Ok(id)
            }
            Err(e) => Err(e),
        }
    }

    /// A scratch file's place in the store's folder, its own for each call: written by a slow
    /// writer (a command's whole output) before it is kept (`adopt`), taken away by `sweep`
    /// if a crash leaves it.
    pub fn scratch(&self) -> PathBuf {
        // Allocated: the name, once per scratch file.
        self.dir.join(format!(
            "{TMP}{}.s{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }

    /// Keeps `bytes` (once: a file already kept is not written again); answers its id.
    pub fn put(&self, bytes: &[u8]) -> io::Result<String> {
        let id = hex(&id_of(bytes));
        if self
            .path(&id)
            .metadata()
            .is_ok_and(|m| m.len() == bytes.len() as u64)
        {
            touch(&self.path(&id));
            return Ok(id);
        }
        self.write(|out, hash| {
            hash.update(bytes);
            io::Write::write_all(out, bytes)
        })
    }

    /// Keeps the file at `path`, read a piece at a time (a file of any size is never held in
    /// memory whole); answers its id.
    pub fn put_path(&self, path: &std::path::Path) -> io::Result<String> {
        let mut from = std::fs::File::open(path)?;
        // Allocated: one buffer for the whole copy.
        let mut buf = vec![0; 256 * 1024];
        self.write(|out, hash| {
            loop {
                let n = io::Read::read(&mut from, &mut buf)?;
                if n == 0 {
                    return Ok(());
                }
                hash.update(&buf[..n]);
                io::Write::write_all(out, &buf[..n])?;
            }
        })
    }

    /// Writes a file beside its place, `fill` giving its bytes and their hash, then renames it
    /// to its id: a crash never leaves half a file under its id, and a machine that stops keeps
    /// what a message names (on disk before the rename).
    fn write(
        &self,
        fill: impl FnOnce(&mut std::fs::File, &mut Sha256) -> io::Result<()>,
    ) -> io::Result<String> {
        std::fs::create_dir_all(&self.dir)?;
        // One name per writer: two front ends keeping the same file never write the same one.
        // Allocated: the name, once per file kept.
        let tmp = self.dir.join(format!(
            "{TMP}{}.{:?}.{}",
            std::process::id(),
            std::thread::current().id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        // The scratch written, then flushed only when its content is not kept already (a file
        // kept again by its path): that one stays as it is, and the links to it (`link`) with
        // it. Renamed over, it would leave a link holding a second copy.
        let written = (|| {
            let mut out = std::fs::File::create(&tmp)?;
            let mut hash = Sha256::new();
            fill(&mut out, &mut hash)?;
            let mut id = [0; 16];
            id.copy_from_slice(&hash.finalize()[..16]);
            let id = hex(&id);
            let len = out.metadata()?.len();
            let kept = self.path(&id).metadata().is_ok_and(|m| m.len() == len);
            if !kept {
                out.sync_data()?;
            }
            Ok::<_, io::Error>((id, kept))
        })();
        let (id, kept) = match written {
            Ok(written) => written,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        };
        let path = self.path(&id);
        if kept {
            let _ = std::fs::remove_file(&tmp);
            touch(&path);
            return Ok(id);
        }
        match std::fs::rename(&tmp, &path) {
            Ok(()) => Ok(id),
            // Another writer kept it first: the same bytes.
            Err(_) if path.exists() => {
                let _ = std::fs::remove_file(&tmp);
                Ok(id)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    /// The file of id `hex`; None: not kept here, or unreadable (said in the log). A file whose
    /// bytes are not those of its id (a disk that lost them) is taken away: the next time the
    /// same content is kept, it is written again.
    pub fn get(&self, hex: &str) -> Option<Arc<[u8]>> {
        let id = parse(hex)?;
        let path = self.path(hex);
        match std::fs::read(&path) {
            Ok(b) if id_of(&b) == id => Some(Arc::from(b)),
            Ok(_) => {
                tracing::warn!("file {hex}: its bytes changed on disk, set aside");
                let _ = std::fs::remove_file(&path);
                None
            }
            Err(e) => {
                tracing::warn!("file {hex}: {e}");
                None
            }
        }
    }

    /// The first `n` bytes of the file of id `hex` at most (what tells what it is), and its
    /// length; None: not kept here.
    pub fn head(&self, hex: &str, n: usize) -> Option<(Vec<u8>, u64)> {
        parse(hex)?;
        let file = std::fs::File::open(self.path(hex)).ok()?;
        let len = file.metadata().ok()?.len();
        // Allocated: the head read, `n` bytes at most.
        let mut head = Vec::with_capacity(n.min(len as usize));
        io::Read::read_to_end(&mut io::Read::take(file, n as u64), &mut head).ok()?;
        Some((head, len))
    }

    /// Where the file of id `hex` is, as a message names it: from a1pa's data folder, under its
    /// extension `ext` (a link to the kept file: no byte more, and an agent's tools know how to
    /// open it by it). Without a link (a disk that has none), the kept file itself.
    pub fn link(&self, hex: &str, ext: Option<&str>) -> String {
        if let Some(ext) = ext {
            let linked = self.path(hex).with_extension(ext);
            // Linked by another writer at the same moment: its link serves as well.
            if linked.exists()
                || std::fs::hard_link(self.path(hex), &linked).is_ok()
                || linked.exists()
            {
                // Allocated: the name the message holds.
                return format!("{SHOWN}{hex}.{ext}");
            }
        }
        format!("{SHOWN}{hex}")
    }

    /// `text` with the files it names (`link`) where they are on this machine; borrowed when
    /// it names none.
    pub fn expand<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        // Allocated: the words looked for, and below what they become (a message that names a
        // file, once per call).
        let named = format!("{KEPT_AT} {SHOWN}");
        if !text.contains(&named) {
            return std::borrow::Cow::Borrowed(text);
        }
        let here = format!(
            "{KEPT_AT} {}{}",
            self.dir.display(),
            std::path::MAIN_SEPARATOR
        );
        std::borrow::Cow::Owned(text.replace(&named, &here))
    }

    /// `text` with the files it names where they are on this machine named back as a message
    /// names them (`expand` undone): what a tool said goes in the journal, which keeps no path
    /// of a machine's own; borrowed when it names none.
    pub fn shrink<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        // Allocated: the words looked for, and below what they become (a result that names a
        // kept file, once).
        let here = format!(
            "{KEPT_AT} {}{}",
            self.dir.display(),
            std::path::MAIN_SEPARATOR
        );
        if !text.contains(&here) {
            return std::borrow::Cow::Borrowed(text);
        }
        std::borrow::Cow::Owned(text.replace(&here, &format!("{KEPT_AT} {SHOWN}")))
    }

    /// Takes away what writers a crash stopped left beside the files, an hour old or more (a
    /// writer at work is younger).
    pub fn sweep(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let hour = std::time::Duration::from_secs(3600);
        for e in entries.flatten() {
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= hour));
            if old && e.file_name().to_string_lossy().starts_with(TMP) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// A file kept already, kept again: dated now, so that the collection of the files nothing names
/// (`purge::sweep`) leaves it for its grace, whatever names it from now on. A file that will not
/// take the date keeps its own (said in the log): it is only collected once nothing names it.
fn touch(path: &std::path::Path) {
    let dated = std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(std::time::SystemTime::now()));
    if let Err(e) = dated {
        tracing::debug!("dating {} again: {e}", path.display());
    }
}

/// The start of the name of a file being written (`Store::write`).
const TMP: &str = ".w.";
/// How a message names a kept file (`Store::link`): the words before it, and its folder as seen
/// from a1pa's data folder.
pub const KEPT_AT: &str = "kept at";
pub(crate) const SHOWN: &str = "files/";
/// Tells apart two files written by the same thread at once.
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_kept_twice_is_kept_once_under_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let a = store.put(b"same bytes").unwrap();
        let b = store.put(b"same bytes").unwrap();
        assert_eq!(a, b);
        assert_ne!(store.put(b"other bytes").unwrap(), a);
        assert_eq!(&store.get(&a).unwrap()[..], b"same bytes");
        let kept = std::fs::read_dir(dir.path().join("files")).unwrap().count();
        assert_eq!(kept, 2);
        assert_eq!(parse(&a), Some(id_of(b"same bytes")));
        assert!(store.get("../../etc/passwd").is_none());
        // A file on disk, kept by its path, has the same id as its bytes.
        let src = dir.path().join("photo.jpg");
        std::fs::write(&src, b"same bytes").unwrap();
        assert_eq!(store.put_path(&src).unwrap(), a);
        assert_eq!(store.head(&a, 4), Some((b"same".to_vec(), 10)));
        // Bytes a disk lost: set aside, and written again by the next keep.
        std::fs::write(store.path(&a), [0; 10]).unwrap();
        assert!(store.get(&a).is_none());
        store.put(b"same bytes").unwrap();
        assert_eq!(&store.get(&a).unwrap()[..], b"same bytes");
    }

    /// A file kept again by its path leaves the one kept as it is: its link (`files/<id>.png`)
    /// still names the same bytes on the disk, never a second copy; it is only dated again
    /// (the collection of the files nothing names leaves it its grace).
    #[test]
    fn a_file_kept_again_by_its_path_stays_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let src = dir.path().join("shot.png");
        std::fs::write(&src, b"\x89PNG\r\n\x1a\nsome pixels").unwrap();
        let id = store.put_path(&src).unwrap();
        let link = dir.path().join(store.link(&id, Some("png")));
        let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
        std::fs::File::options()
            .write(true)
            .open(store.path(&id))
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        assert_eq!(store.put_path(&src).unwrap(), id);
        let kept = std::fs::metadata(store.path(&id)).unwrap();
        assert!(kept.modified().unwrap() > long_ago, "dated again");
        // Still one file under two names: what is written through the link is the file's.
        std::fs::write(&link, b"through the link").unwrap();
        assert_eq!(std::fs::read(store.path(&id)).unwrap(), b"through the link");
        let files = std::fs::read_dir(store.dir()).unwrap().count();
        assert_eq!(files, 2, "the file and its link, no scratch left");
    }

    #[test]
    fn a_file_is_sorted_by_its_bytes_not_its_name() {
        assert_eq!(sort(b"\x89PNG\r\n\x1a\n...."), Sort::Image("image/png"));
        assert_eq!(sort(b"\xff\xd8\xff\xe0"), Sort::Image("image/jpeg"));
        assert_eq!(sort(b"RIFF\0\0\0\0WEBPVP8 "), Sort::Image("image/webp"));
        assert_eq!(sort(b"%PDF-1.7\n"), Sort::Pdf);
        assert_eq!(sort("fn main() {}\n// été".as_bytes()), Sort::Text);
        assert_eq!(sort(b"PK\x03\x04\0\0"), Sort::Other);
        assert_eq!(sort(b"BMW and Mercedes, the two of them."), Sort::Text);
        let bmp = b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0";
        assert_eq!(sort(bmp), Sort::Image("image/bmp"));
        // A character cut by the end of the sample is still text.
        let mut long = "a".repeat(SNIFF - 1).into_bytes();
        long.extend("é".as_bytes());
        assert_eq!(sort(&long), Sort::Text);
    }

    #[test]
    fn bytes_travel_as_base64() {
        let b = Bytes(Arc::from(&b"\0\x01hi"[..]));
        let json = serde_json::to_string(&b).unwrap();
        assert_eq!(json, "\"AAFoaQ==\"");
        assert_eq!(serde_json::from_str::<Bytes>(&json).unwrap(), b);
    }
}
