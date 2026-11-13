//! A sync's note in the data folder (`Inner::sync_note`): it says a sync is under way, with the
//! reference HEAD was kept under and what its integration left, so that one a1pa's closing cut
//! short is taken up again.

use std::path::Path;

use alpaa_git::Record;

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
}

/// What marks a note's first line once its integration is left to the user.
const PARKED: &str = "\tparked";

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
    let (kept, parked) = match first.strip_suffix(PARKED) {
        Some(kept) => (kept, true),
        None => (first, false),
    };
    Some(Note {
        // Owned: the run keeps the reference's name.
        kept: kept.to_string(),
        record,
        parked,
    })
}

/// Notes a sync under way at `note`, with the reference HEAD was kept under (empty: none yet),
/// whether its integration is left to the user, and what that integration left, written whole
/// or not at all. A note that does not write only loses the taking up of a sync cut short:
/// said in the log.
pub(super) fn note_under_way(note: &Path, kept: &str, record: Option<&Record>, parked: bool) {
    // Allocated: the note's few bytes (a reference, the record of a conflict), once a change.
    let mut bytes = kept.as_bytes().to_vec();
    if parked {
        bytes.extend_from_slice(PARKED.as_bytes());
    }
    if let Some(record) = record {
        bytes.push(b'\n');
        bytes.extend(record.to_bytes());
    }
    if let Err(e) = crate::saver::write_atomic(note, &bytes) {
        tracing::warn!("sync: its note does not write ({e})");
    }
}
