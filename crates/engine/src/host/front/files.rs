//! A front end's files: kept by the host, waited for as long as a file takes (a large one crosses
//! the link and is written: three seconds are not enough, and a front end that gave up would show
//! a failure while the host finishes), and an image's address fetched by the front end itself,
//! never by the host, which runs one front end's commands one after another.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::Front;
use crate::conversations::Attachment;
use crate::files::Bytes;
use crate::host::commands::Command;

/// How long a file's keeping is awaited.
const FILE_WAIT: Duration = Duration::from_secs(600);

impl Front {
    /// Keeps a file joined to a message; answers it as the draft lists it. None: no answer.
    pub fn put_file(&self, name: String, data: Bytes) -> Option<Option<Attachment>> {
        self.ask_within(Command::put_file { name, data }, FILE_WAIT)
    }

    /// Keeps a file of this machine's disk by its path: the host reads it itself.
    pub fn put_path(&self, path: PathBuf) -> Option<Option<Attachment>> {
        self.ask_within(Command::put_path { path }, FILE_WAIT)
    }

    /// A file picked under the `@` (`Command::file_picked`): read and kept by the host when
    /// `join`, waited for as a file is. None: no answer; Some(None): nothing joined.
    pub fn file_picked_read(
        &self,
        id: String,
        path: String,
        lines: Option<(u32, u32)>,
        join: bool,
    ) -> Option<Option<Attachment>> {
        let picked = Command::file_picked {
            id,
            path,
            lines,
            join,
        };
        self.ask_within(picked, FILE_WAIT)
    }

    /// An image's address of a copied page, fetched here, then kept by the host. It waits for
    /// the network: off the screen's thread.
    pub fn fetch_file(&self, url: &str) -> Option<Attachment> {
        let (name, bytes) = crate::files::fetch(url)?;
        self.put_file(name, Bytes(Arc::from(bytes))).flatten()
    }
}
