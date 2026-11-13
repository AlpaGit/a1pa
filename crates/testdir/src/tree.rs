//! A folder's directories and files, read once: a fixture made once per test binary (a few
//! repositories git set up), written again for each test that starts from it. A git process
//! costs tens of milliseconds under Windows, a file a fraction of one. Where the folder it was
//! made in shows in a git config (a remote's path), it is marked, and written back as the new
//! folder.

use std::path::{Path, PathBuf};

/// What a folder held, each path relative to it: None for a directory, else the file's bytes.
/// The bit that runs a file is not kept (a hook a test needs is written by the test), and a link is
/// read as what it leads to: a fixture holds none.
pub struct Tree(Vec<(PathBuf, Option<Vec<u8>>)>);

/// The forms a folder takes in a git config: escaped as git writes a Windows path, with forward
/// slashes as the tests write it, and as it is.
fn forms(base: &Path) -> [(String, &'static str); 3] {
    let raw = base.to_string_lossy();
    [
        (raw.replace('\\', "\\\\"), "{base-escaped}"),
        (raw.replace('\\', "/"), "{base-slashed}"),
        (raw.into_owned(), "{base}"),
    ]
}

impl Tree {
    /// What `root` holds, its git configs marked where `base` shows. Git's sample hooks are left
    /// out: they never run.
    pub fn take(root: &Path, base: &Path) -> Tree {
        let mut out = Vec::new();
        let mut todo = vec![root.to_path_buf()];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).expect("read_dir") {
                let path = entry.expect("entry").path();
                let rel = path.strip_prefix(root).expect("inside").to_path_buf();
                if path.is_dir() {
                    out.push((rel, None));
                    todo.push(path);
                } else if path.extension().is_none_or(|e| e != "sample") {
                    let mut bytes = std::fs::read(&path).expect("read");
                    if path.file_name().is_some_and(|n| n == "config") {
                        let mut text = String::from_utf8(bytes).expect("a config is text");
                        for (form, mark) in forms(base) {
                            text = text.replace(&form, mark);
                        }
                        bytes = text.into_bytes();
                    }
                    out.push((rel, Some(bytes)));
                }
            }
        }
        // Parents before what they hold.
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Tree(out)
    }

    /// Writes it into `root`, `base` where its configs name the folder they were made in.
    pub fn put(&self, root: &Path, base: &Path) {
        std::fs::create_dir_all(root).expect("dir");
        for (rel, bytes) in &self.0 {
            let path = root.join(rel);
            let Some(bytes) = bytes else {
                std::fs::create_dir_all(&path).expect("dir");
                continue;
            };
            if path.file_name().is_some_and(|n| n == "config") {
                let mut text = String::from_utf8_lossy(bytes).into_owned();
                for (form, mark) in forms(base) {
                    text = text.replace(mark, &form);
                }
                std::fs::write(&path, text).expect("write");
            } else {
                std::fs::write(&path, bytes).expect("write");
            }
        }
    }
}
