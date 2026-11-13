//! The Shortcuts section's changes to the keys file (`alpaa_engine::keys::set`): written off the
//! window's thread, then applied as an edit made in another program is (`look`); and the file as
//! it was, put back by the notice's Undo. A file the section writes first starts as the palette's
//! "Edit the keys" writes it: every action listed, commented out, the one changed set in its place.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui::App;

use super::UserKeys;

/// Held while the file is read and written again: two changes close together, or an Undo while
/// a change is on its way, each find the file the other left.
static WRITING: Mutex<()> = Mutex::new(());

/// Why a change did not reach the file: said under its row.
pub enum Unwritten {
    /// The file is not UTF-8 text: it is left as it is.
    NotText,
    /// The system's own words (the file held by another program, a disk that refuses).
    Io(String),
}

/// Whether the keys file names action `action`, as it last applied: its keys are the user's.
pub fn named(action: &str, cx: &App) -> bool {
    cx.try_global::<UserKeys>()
        .is_some_and(|k| k.named.iter().any(|n| n == action))
}

/// Action `action` (by its name) given `keys` in the file (empty: none at all; None: a1pa's own
/// again); `done` gets the file as it was (None: there was none), for the notice's Undo, once the
/// new one is written and applied; `failed` says why it was not.
pub fn set(
    action: &'static str,
    keys: Option<Vec<String>>,
    cx: &mut App,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
    failed: impl FnOnce(Unwritten, &mut App) + 'static,
) {
    let Some(file) = path(cx) else {
        return;
    };
    // Owned: the file as first written, in the interface's language, made here (its words are
    // the window's) for the change that finds no file; a few Ko, once per change. And a1pa's
    // keys for the action, for the line given back.
    let (first, ours) = (super::first_text(), super::ours(action));
    cx.spawn(async move |cx| {
        let written = cx
            .background_executor()
            .spawn(async move {
                // A writer that panicked left the file as it was: it is read again all the same.
                let _held = WRITING.lock().unwrap_or_else(|e| e.into_inner());
                // Owned: the file's text, a few Ko at most, kept for the Undo.
                let before = match std::fs::read_to_string(&file) {
                    Ok(text) => Some(text),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                        return Err(Unwritten::NotText);
                    }
                    Err(e) => {
                        tracing::warn!("keys.toml was not changed, it could not be read: {e}");
                        return Err(Unwritten::Io(e.to_string()));
                    }
                };
                // Owned: the file's new text, once per change.
                let text = alpaa_engine::keys::set(
                    before.as_deref().unwrap_or(&first),
                    action,
                    keys.as_deref(),
                    &ours,
                );
                write(&file, Some(&text)).map_err(|e| Unwritten::Io(e.to_string()))?;
                Ok(before)
            })
            .await;
        let _ = cx.update(|cx| match written {
            Ok(before) => {
                super::look(cx);
                done(before, cx);
            }
            Err(why) => failed(why, cx),
        });
    })
    .detach();
}

/// The file put back as it was before the section changed it (`before`; None: there was none,
/// and it goes); `failed` says why it was not.
pub fn restore(
    before: Option<String>,
    cx: &mut App,
    failed: impl FnOnce(Unwritten, &mut App) + 'static,
) {
    let Some(file) = path(cx) else {
        return;
    };
    cx.spawn(async move |cx| {
        let written = cx
            .background_executor()
            .spawn(async move {
                let _held = WRITING.lock().unwrap_or_else(|e| e.into_inner());
                write(&file, before.as_deref())
            })
            .await;
        let _ = cx.update(|cx| match written {
            Ok(()) => super::look(cx),
            // Owned: the system's words, said under the row.
            Err(e) => failed(Unwritten::Io(e.to_string()), cx),
        });
    })
    .detach();
}

/// The file's path, while a1pa follows it.
fn path(cx: &App) -> Option<PathBuf> {
    // Owned: the path, for the thread that writes.
    cx.try_global::<UserKeys>().map(|k| k.file.clone())
}

/// Writes `text` in `file` (None: takes the file away), beside it then moved in place
/// (`keys::save`, which makes the settings' folder first: a1pa may never have written a setting
/// yet).
fn write(file: &Path, text: Option<&str>) -> std::io::Result<()> {
    let done = match text {
        Some(text) => alpaa_engine::keys::save(file, text),
        None => match std::fs::remove_file(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    if let Err(e) = &done {
        tracing::warn!("keys.toml was not written: {e}");
    }
    done
}
