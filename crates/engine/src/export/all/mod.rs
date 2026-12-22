//! Everything a1pa holds for the user, written out to a folder for another program to read
//! (`a1pa-tui export-all <folder>`): the conversations word for word with their tool steps, and
//! what surrounds them (projects, wake-ups, scheduled tasks, presets, settings, work lists).
//! Read only, with no engine asked: a1pa may run meanwhile, and nothing of its data is written,
//! created, locked or repaired. The format is `docs/STORAGE.md` §9.
//!
//! Two parts: `export.json`, small, everything but the messages, written last, so a folder that
//! holds it is whole; and `messages/<id>.jsonl.zst`, a conversation's messages, one JSON object
//! a line. A conversation whose journal did not grow since the folder's last export is not read
//! again.
//!
//! Never a key, a token or a sign-in name: `header` picks what is said of a connector and of the
//! settings field by field, and nothing is copied whole from the settings file.

mod header;
mod messages;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Paths;
use crate::conversations::Meta;

/// The format's name and version, for whoever reads it: raised when a field changes its meaning
/// or goes; a new field does not raise it.
pub const FORMAT: &str = "a1pa-export";
pub const VERSION: u32 = 1;

/// The file that says what the folder holds.
pub const HEADER: &str = "export.json";
/// The folder of the conversations' messages.
const MESSAGES: &str = "messages";

/// Which conversations' messages are written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    /// Every one out of the trash.
    All,
    /// These alone, by their ids; the header still lists them all.
    These(Vec<String>),
    /// None: the header alone, to see what there is.
    None,
}

/// What an export did.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Done {
    pub folder: PathBuf,
    /// The conversations the header lists.
    pub conversations: usize,
    /// Those whose messages were written now, and those already there and still whole.
    pub written: usize,
    pub kept: usize,
    /// The messages written now, and their files' bytes.
    pub messages: u64,
    pub bytes: u64,
    /// Asked for by id, and not among the conversations out of the trash.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("the export goes to a folder outside a1pa's own data")]
    InsideData,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// `source`, said with the path it happened on.
fn at(path: &Path) -> impl FnOnce(std::io::Error) -> ExportError + '_ {
    move |source| ExportError::Io {
        // Owned: the error outlives the export.
        path: path.to_path_buf(),
        source,
    }
}

/// A conversation's file of messages, as the header names it.
// Clone: kept from the folder's last header into the new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    /// From the export's folder, with `/`.
    path: String,
    /// The journal's pages it holds: the id after its last message's last page. An export made
    /// later says more when the conversation went on.
    pages: u64,
    messages: u64,
    bytes: u64,
}

/// What a folder's last header says of its files, all this version needs of it.
#[derive(Default, Deserialize)]
struct Before {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    conversations: Vec<BeforeOne>,
}

#[derive(Deserialize)]
struct BeforeOne {
    id: String,
    #[serde(default)]
    file: Option<File>,
}

/// Writes to `folder` what `paths` holds (created if missing, brought up to date otherwise).
pub fn run(paths: &Paths, folder: &Path, which: &Which) -> Result<Done, ExportError> {
    let folder = std::path::absolute(folder).map_err(at(folder))?;
    if inside(&folder, &paths.data) {
        return Err(ExportError::InsideData);
    }
    let texts = folder.join(MESSAGES);
    std::fs::create_dir_all(&texts).map_err(at(&texts))?;
    // Asked again now that it exists: a link made there before could lead into a1pa's data.
    if inside(&texts, &paths.data) {
        return Err(ExportError::InsideData);
    }
    let mut before = files_before(&folder);

    let mut metas = crate::command_line::offline::conversations(paths);
    let trashed = metas.iter().filter(|m| m.trashed.is_some()).count();
    metas.retain(|m| m.trashed.is_none());
    // The folder's listing has no order: the oldest first, then by id.
    metas.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));

    let mut done = Done {
        conversations: metas.len(),
        ..Done::default()
    };
    if let Which::These(ids) = which {
        done.missing = ids
            .iter()
            .filter(|id| metas.iter().all(|m| m.id != **id))
            // Owned: the answer outlives the question.
            .cloned()
            .collect();
    }
    // Allocated: each conversation's pages and file, once per export.
    let mut held: Vec<(Option<u64>, Option<File>)> = Vec::with_capacity(metas.len());
    for meta in &metas {
        let pages = messages::pages(paths, meta);
        let kept = before
            .remove(&meta.id)
            .filter(|f| Some(f.pages) == pages && is_whole(&folder, f));
        let asked = match which {
            Which::All => true,
            Which::These(ids) => ids.contains(&meta.id),
            Which::None => false,
        };
        let file = match kept {
            Some(f) => {
                done.kept += usize::from(asked);
                Some(f)
            }
            None if asked => {
                let f = write_one(paths, meta, &texts)?;
                done.written += 1;
                done.messages += f.messages;
                done.bytes += f.bytes;
                Some(f)
            }
            None => None,
        };
        held.push((pages, file));
    }

    let header = header::build(paths, &metas, held, trashed);
    // Allocated: the header whole, a kilobyte or so per conversation.
    let text = serde_json::to_vec_pretty(&header)
        .map_err(|e| at(&folder.join(HEADER))(std::io::Error::other(e)))?;
    put(&folder.join(HEADER), |out| out.write_all(&text))?;
    done.folder = folder;
    Ok(done)
}

/// The messages of `meta`'s conversation, written to their file.
fn write_one(paths: &Paths, meta: &Meta, texts: &Path) -> Result<File, ExportError> {
    let name = format!("{}.jsonl.zst", meta.id);
    let path = texts.join(&name);
    let mut said = messages::Said::default();
    put(&path, |out| {
        said = messages::write(paths, meta, out)?;
        Ok(())
    })?;
    let bytes = std::fs::metadata(&path).map_err(at(&path))?.len();
    Ok(File {
        path: format!("{MESSAGES}/{name}"),
        pages: said.pages,
        messages: said.messages,
        bytes,
    })
}

/// Writes `path` whole or not at all: beside, then renamed.
fn put(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(), ExportError> {
    let beside = path.with_extension("part");
    // What an export cut short left there, or a link: removed, never written through.
    match std::fs::remove_file(&beside) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(at(&beside)(e)),
        _ => {}
    }
    let mut out = std::fs::File::create_new(&beside).map_err(at(&beside))?;
    let wrote = write(&mut out);
    drop(out);
    match wrote.and_then(|()| std::fs::rename(&beside, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            // What was half written is of no use; its own failure to go changes nothing.
            let _ = std::fs::remove_file(&beside);
            Err(at(path)(e))
        }
    }
}

/// The files the folder's last export left, by conversation; none for a first export, or one of
/// another version (every conversation is then written again).
fn files_before(folder: &Path) -> HashMap<String, File> {
    let read = std::fs::read(folder.join(HEADER)).ok();
    let before: Before = read
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    if before.version != VERSION {
        return HashMap::new();
    }
    before
        .conversations
        .into_iter()
        .filter_map(|c| Some((c.id, c.file?)))
        .collect()
}

/// Whether the file `f` names is still there with the length it was written with.
fn is_whole(folder: &Path, f: &File) -> bool {
    std::fs::metadata(folder.join(&f.path)).is_ok_and(|m| m.len() == f.bytes)
}

/// Whether `folder` (absolute, it may not exist yet) is in `data`: an export never writes there.
fn inside(folder: &Path, data: &Path) -> bool {
    let Ok(data) = std::fs::canonicalize(data) else {
        return folder.starts_with(data);
    };
    // Its nearest folder that exists, links followed: what is missing under it is made by us.
    folder
        .ancestors()
        .find_map(|dir| std::fs::canonicalize(dir).ok())
        .is_some_and(|dir| dir.starts_with(&data))
}
