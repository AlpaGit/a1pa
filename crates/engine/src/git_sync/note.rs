//! A sync's note in the data folder (`Inner::sync_note`): it says a sync is under way, with the
//! reference HEAD was kept under and what its integration left, so that one a1pa's closing cut
//! short is taken up again.

use std::io::BufRead;
use std::path::Path;

use alpaa_git::Record;
use serde::{Deserialize, Serialize};

/// Only this explicitly requested copy revision may be retried after a cut; later commits
/// made in the copy need another user gesture.
#[derive(Serialize, Deserialize)]
pub(super) struct CopyRequest {
    pub(super) copy: crate::copies::WorkCopy,
    pub(super) head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) by: Option<String>,
}

/// Nothing is left halfway now: no longer under way.
pub(crate) fn forget(note: &Path) {
    if let Err(e) = std::fs::remove_file(note)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("sync: its note does not go ({e})");
    }
}

/// A sync's note, as `note_under_way` wrote it.
pub(super) struct Note {
    pub(super) kept: String,
    pub(super) record: Option<Record>,
    /// Its integration was left to the user (`SyncSaid::Halfway`): never given up after a
    /// restart while it is under way.
    pub(super) parked: bool,
    pub(super) copy: Option<CopyRequest>,
}

/// What marks a note's first line once its integration is left to the user.
const PARKED: &str = "\tparked";
const COPY: &str = "\tcopy=";

/// The note at `note`, when there is one: the reference HEAD was kept under (its first line,
/// empty while none yet, `PARKED` after it once left to the user), then what the integration
/// left (`Record::to_bytes`).
pub(super) fn read_note(note: &Path) -> Option<Note> {
    let bytes = std::fs::read(note).ok()?;
    let (first, record) = match bytes.iter().position(|b| *b == b'\n') {
        Some(at) => (&bytes[..at], Record::from_bytes(&bytes[at + 1..])),
        None => (&bytes[..], None),
    };
    // Not UTF-8 (damaged): no note, rather than a reference made up of what it holds.
    let first = std::str::from_utf8(first).ok()?;
    let (first, copy) = match first.split_once(COPY) {
        Some((first, copy)) => (first, Some(serde_json::from_str(copy).ok()?)),
        None => (first, None),
    };
    let (kept, parked) = match first.strip_suffix(PARKED) {
        Some(kept) => (kept, true),
        None => (first, false),
    };
    Some(Note {
        // Owned: the run keeps the reference's name.
        kept: kept.to_string(),
        record,
        parked,
        copy,
    })
}

/// Notes a sync under way at `note`, with the reference HEAD was kept under (empty: none yet),
/// whether its integration is left to the user, and what that integration left, written whole
/// or not at all. A note that does not write only loses the taking up of a sync cut short:
/// said in the log.
pub(super) fn note_under_way(note: &Path, kept: &str, record: Option<&Record>, parked: bool) {
    // The immutable requested revision survives every update of the merge's recovery record.
    let copy = read_copy(note);
    if let Err(e) = write_note(note, kept, record, parked, copy.as_ref()) {
        tracing::warn!("sync: its note does not write ({e})");
    }
}

/// Only the header is needed while rewriting a record. Never decode and allocate the growing
/// conflict record a second time just to retain its small request.
fn read_copy(note: &Path) -> Option<CopyRequest> {
    let file = std::fs::File::open(note).ok()?;
    // One reusable header buffer per checkpoint, independent of the conflict record's size.
    let mut header = String::new();
    std::io::BufReader::new(file).read_line(&mut header).ok()?;
    serde_json::from_str(header.trim_end().split_once(COPY)?.1).ok()
}

/// Set before the requested merge starts, or clear once it has finished. A failed first write
/// must stop the action before mutation: its recovery cannot silently lose the requested copy.
pub(super) fn note_copy(note: &Path, copy: Option<&CopyRequest>) -> std::io::Result<()> {
    match read_note(note) {
        Some(n) => write_note(note, &n.kept, n.record.as_ref(), n.parked, copy),
        None => write_note(note, "", None, false, copy),
    }
}

/// The backup's planned name and the requested revision publish together before mutation.
pub(super) fn start_copy(note: &Path, kept: &str, copy: &CopyRequest) -> std::io::Result<()> {
    write_note(note, kept, None, false, Some(copy))
}

fn write_note(
    note: &Path,
    kept: &str,
    record: Option<&Record>,
    parked: bool,
    copy: Option<&CopyRequest>,
) -> std::io::Result<()> {
    // Allocated: the note's few bytes (a reference, the record of a conflict), once a change.
    let mut bytes = kept.as_bytes().to_vec();
    if parked {
        bytes.extend_from_slice(PARKED.as_bytes());
    }
    if let Some(copy) = copy {
        bytes.extend_from_slice(COPY.as_bytes());
        serde_json::to_writer(&mut bytes, copy)?;
    }
    if let Some(record) = record {
        bytes.push(b'\n');
        bytes.extend(record.to_bytes());
    }
    crate::saver::write_atomic(note, &bytes)
}
