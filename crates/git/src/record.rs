//! What a sync's integration left when it stopped (on conflicts, or a merge a hook would not
//! commit), so that giving it up keeps everything someone else did since: the index entries that
//! differ from HEAD's, what each file in conflict held, the operation's own mark (one the user
//! starts from the same commit has another), and what a1pa wrote since (its models'
//! resolutions, the versions kept both ways). Kept with the sync's note, it holds across a1pa's
//! closing.
//!
//! Giving it up keeps everything someone else did since (`give_up::take_back`).

use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::run::{GitError, git};
use crate::snapshot::{Print, head_commit};
use crate::{LOCAL, Operation, find};

/// The operation's own mark in a rebase's folder: git takes the folder away when the rebase
/// ends, and one the user starts has none.
const MARK: &str = "a1pa-sync";
/// The record's form on disk, its first field.
const FORM: &str = "1";

/// What an integration left when it stopped, and what a1pa wrote since.
#[derive(Debug, PartialEq, Eq)]
pub struct Record {
    /// The operation's mark: `merge <MERGE_HEAD> <its time>`, or `rebase <the mark's>`.
    pub(crate) sign: String,
    /// The commit HEAD was on.
    pub(crate) head: String,
    /// The index entries that differ from HEAD's, sorted by path: `<mode> <id> <status>` for a
    /// path at stage 0 or gone (`D`), `U` and each stage's entry for one in conflict.
    pub(crate) entries: Vec<(String, String)>,
    /// The files in conflict, and what each held.
    pub(crate) prints: Vec<(String, Print)>,
    /// What a1pa wrote since, each file's last.
    pub(crate) ours: Vec<(String, Print)>,
}

impl Record {
    pub(crate) fn entry(&self, path: &str) -> Option<&str> {
        find_in(&self.entries, path).map(String::as_str)
    }

    /// A file a1pa wrote (a model's resolution, a version kept both ways), and the bytes it
    /// wrote: giving up takes it back with the operation while it still holds them.
    pub fn wrote(&mut self, path: &str, bytes: &[u8]) {
        self.wrote_print(path, Print::of(bytes));
    }

    /// The same, for what `path` holds now in the repository at `root` (a version kept both ways
    /// as git wrote it: a link, a submodule's folder, are printed as they are).
    pub fn wrote_at(&mut self, root: &Path, path: &str) {
        self.wrote_print(path, Print::at(&root.join(path)));
    }

    fn wrote_print(&mut self, path: &str, print: Print) {
        match self.ours.iter_mut().find(|(p, _)| p == path) {
            Some((_, was)) => *was = print,
            // Owned: the record keeps the path past the call.
            None => self.ours.push((path.to_string(), print)),
        }
    }

    /// a1pa staged `paths` in `folder`'s repository (a resolution added, versions kept both
    /// ways): their index entries as they are now are its own, and a later change to them is
    /// someone else's. Unread, the entries before stay: what changed then is taken for someone
    /// else's, and nothing of theirs is committed.
    pub async fn staged(&mut self, folder: &Path, paths: &[&str]) {
        let Ok(repo) = find(folder).await else { return };
        // A few words, once a file written.
        let mut args = vec![
            "--literal-pathspecs",
            "diff-index",
            "--cached",
            "-z",
            "--no-renames",
            "HEAD",
            "--",
        ];
        args.extend(paths);
        let Ok(raw) = git(&repo.root, &args, LOCAL).await else {
            return;
        };
        let now = parse_entries(&raw, "");
        self.entries.retain(|(p, _)| !paths.contains(&p.as_str()));
        self.entries.extend(now);
        self.entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    }

    /// Whether `other`, taken later, is of the same stop of the same operation: HEAD where it
    /// was (a merge a hook would not commit), not a rebase on its next commit.
    pub fn same_stop(&self, other: &Record) -> bool {
        self.sign == other.sign && self.head == other.head
    }

    /// Whether the operation under way in `folder`'s repository is still the one recorded (its
    /// mark): one the user started since (after giving it up) is theirs.
    pub async fn holds(&self, folder: &Path) -> bool {
        let Ok(repo) = find(folder).await else {
            return false;
        };
        own_kind(&repo.git_dir)
            .and_then(|what| sign(&repo.git_dir, what, false))
            .is_some_and(|s| s == self.sign)
    }

    /// Whether someone staged or unstaged a path since the record (an agent's turn, the user),
    /// a1pa's own staging aside (`staged`): going on with the operation would commit their work
    /// into it. Unreadable: taken as staged, so nothing of theirs goes.
    pub async fn staged_by_others(&self, folder: &Path) -> bool {
        let Ok(repo) = find(folder).await else {
            return true;
        };
        let Ok(now) = entries(&repo.root).await else {
            return true;
        };
        let changed = |path: &str, is: Option<&str>| self.entry(path) != is;
        now.iter().any(|(p, e)| changed(p, Some(e.as_str())))
            || self
                .entries
                .iter()
                .any(|(p, _)| find_in(&now, p).is_none() && changed(p, None))
    }

    /// The record as the sync's note keeps it: its fields, each ended by a NUL.
    pub fn to_bytes(&self) -> Vec<u8> {
        // Allocated: the note's content, once a change of the record.
        let mut out = Vec::new();
        let put = |out: &mut Vec<u8>, s: &str| {
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        };
        put(&mut out, FORM);
        put(&mut out, &self.sign);
        put(&mut out, &self.head);
        // Allocated: a count's few digits, three times.
        put(&mut out, &self.entries.len().to_string());
        for (path, entry) in &self.entries {
            put(&mut out, path);
            put(&mut out, entry);
        }
        for list in [&self.prints, &self.ours] {
            put(&mut out, &list.len().to_string());
            for (path, print) in list {
                put(&mut out, path);
                write_print(&mut out, *print);
                out.push(0);
            }
        }
        out
    }

    /// A record as `to_bytes` wrote it (None: torn, or of another form).
    pub fn from_bytes(bytes: &[u8]) -> Option<Record> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut f = text.split('\0');
        if f.next()? != FORM {
            return None;
        }
        // Owned: the record outlives the note's bytes.
        let (sign, head) = (f.next()?.to_string(), f.next()?.to_string());
        let entries = pairs(&mut f, |e| Some(e.to_string()))?;
        let prints = pairs(&mut f, print_of)?;
        let ours = pairs(&mut f, print_of)?;
        Some(Record {
            sign,
            head,
            entries,
            prints,
            ours,
        })
    }
}

/// A count, then as many paths each with its value, read by `read`.
fn pairs<'t, T>(
    f: &mut impl Iterator<Item = &'t str>,
    read: impl Fn(&str) -> Option<T>,
) -> Option<Vec<(String, T)>> {
    let n: usize = f.next()?.parse().ok()?;
    // Owned: the record outlives the note's bytes.
    (0..n)
        .map(|_| Some((f.next()?.to_string(), read(f.next()?)?)))
        .collect()
}

/// Writes a print at the end of `out`, as the note and the list of what is held write it.
pub(crate) fn write_print(out: &mut Vec<u8>, p: Print) {
    use std::io::Write;
    // Into a vector: no failure.
    let _ = match p {
        Print::File { len, hash } => write!(out, "f {len} {hash:x}"),
        Print::Absent => out.write_all(b"a"),
        Print::Folder => out.write_all(b"d"),
    };
}

pub(crate) fn print_of(text: &str) -> Option<Print> {
    match text {
        "a" => Some(Print::Absent),
        "d" => Some(Print::Folder),
        _ => {
            let (len, hash) = text.strip_prefix("f ")?.split_once(' ')?;
            Some(Print::File {
                len: len.parse().ok()?,
                hash: u64::from_str_radix(hash, 16).ok()?,
            })
        }
    }
}

/// The value of `path` in `list` (sorted by path).
pub(crate) fn find_in<'r, T>(list: &'r [(String, T)], path: &str) -> Option<&'r T> {
    list.binary_search_by(|(p, _)| p.as_str().cmp(path))
        .ok()
        .map(|at| &list[at].1)
}

/// The merge or rebase under way in the git folder `git_dir`, by the name git gives its
/// command (None: none, or another operation).
pub(crate) fn own_kind(git_dir: &Path) -> Option<&'static str> {
    match crate::operation(git_dir)? {
        Operation::Merge => Some("merge"),
        Operation::Rebase => Some("rebase"),
        Operation::CherryPick | Operation::Revert => None,
    }
}

/// The operation's mark, `what` it is (`merge`, `rebase`): a merge's is its MERGE_HEAD and the
/// moment git wrote it; a rebase's is the mark a1pa wrote in its folder (written now when `mark`
/// and none is there yet).
pub(crate) fn sign(git_dir: &Path, what: &str, mark: bool) -> Option<String> {
    if what == "merge" {
        let at = git_dir.join("MERGE_HEAD");
        // Read whole: a commit's id, a line.
        let head = std::fs::read_to_string(&at).ok()?;
        let when = std::fs::metadata(&at)
            .and_then(|m| m.modified())
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_nanos();
        // Allocated: the mark, once a record or a giving up.
        return Some(format!("merge {} {when}", head.trim()));
    }
    let dir = ["rebase-merge", "rebase-apply"]
        .iter()
        .map(|d| git_dir.join(d))
        .find(|d| d.is_dir())?;
    let at = dir.join(MARK);
    // Read whole: the mark, a few characters; allocated: the sign, once a record.
    if let Ok(own) = std::fs::read_to_string(&at) {
        return Some(format!("rebase {}", own.trim()));
    }
    if !mark {
        return None;
    }
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    // Allocated: the mark's words, once a rebase.
    let own = format!("{now}-{}", std::process::id());
    std::fs::write(&at, &own).ok()?;
    Some(format!("rebase {own}"))
}

/// The index entries of the repository at `root` that differ from HEAD's, sorted by path (see
/// `Record::entries`).
pub(crate) async fn entries(root: &Path) -> Result<Vec<(String, String)>, GitError> {
    let (raw, unmerged) = tokio::join!(
        git(
            root,
            &["diff-index", "--cached", "-z", "--no-renames", "HEAD"],
            LOCAL
        ),
        git(root, &["ls-files", "-u", "-z"], LOCAL),
    );
    let mut out = parse_entries(&raw?, &unmerged?);
    out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    Ok(out)
}

/// Each path `diff-index --cached -z` (or `diff-tree -r -z`) wrote in `raw`, with its entry: the
/// index's side, or `U` and each of its stages from `ls-files -u -z` (`unmerged`).
fn parse_entries(raw: &str, unmerged: &str) -> Vec<(String, String)> {
    // Built once: each path changed in the index, with its entry (moved in, a few words each).
    let mut out: Vec<(String, String)> = Vec::new();
    let mut parts = raw.split('\0');
    while let Some(head) = parts.next() {
        let Some(head) = head.strip_prefix(':') else {
            continue;
        };
        let Some(path) = parts.next() else {
            break;
        };
        // `<old mode> <new mode> <old id> <new id> <status>`: the index's side.
        let mut f = head.split(' ').skip(1);
        let (Some(mode), _, Some(id), Some(status)) = (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let entry = match status.starts_with('U') {
            true => {
                // Allocated: the stages' entries, a few.
                let mut e = String::from("U");
                for line in unmerged.split('\0') {
                    if let Some((stage, at)) = line.split_once('\t')
                        && at == path
                    {
                        e.push(' ');
                        e.push_str(stage);
                    }
                }
                e
            }
            // Allocated: the entry in words, once a path.
            false => format!("{mode} {id} {status}"),
        };
        // Owned: the record outlives git's output.
        out.push((path.to_string(), entry));
    }
    out
}

/// What the merge or rebase a sync left under way in `folder`'s repository holds now (None:
/// none is under way): taken as it stops, before anyone else writes, and again each time it
/// stops anew (a rebase on its next commit).
pub async fn record(folder: &Path) -> Result<Option<Record>, GitError> {
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    let Some(what) = own_kind(&repo.git_dir) else {
        return Ok(None);
    };
    let (Some(sign), Some(head)) = (sign(&repo.git_dir, what, true), head_commit(root).await)
    else {
        return Ok(None);
    };
    let entries = entries(root).await?;
    // Built once: each file in conflict and what it holds.
    let prints = entries
        .iter()
        .filter(|(_, e)| e.starts_with('U'))
        // Cloned: the record keeps each path past the entries.
        .map(|(p, _)| (p.clone(), Print::at(&root.join(p))))
        .collect();
    Ok(Some(Record {
        sign,
        head,
        entries,
        prints,
        ours: Vec::new(),
    }))
}

/// What a1pa last wrote at `path`, when it wrote there.
pub(crate) fn ours_at(rec: &Record, path: &str) -> Option<Print> {
    rec.ours
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, print)| *print)
}

/// The bytes of `merge-tree`'s answer read at most: a tree's id and the files in conflict.
const MERGE_TREE_MOST: usize = 4 * 1024 * 1024;

/// What a sync's merge left when it stopped, taken only now (a1pa closed, or ended, between git
/// stopping and its record): None when it is no merge of one commit, or what is there may not be
/// as git left it. The same merge made again aside (`merge-tree`, which touches neither the tree
/// nor the index, labelled as the sync's merge labels its sides) says what git left: its index
/// entries, and each file in conflict as a checkout writes it. Giving it up then holds and
/// writes back every other path someone changed since, as with a record taken in time; a file in
/// conflict not as git left it keeps the merge as it is. A rebase's stop is never made again
/// (its sides' labels are its own): it stays as it is.
pub async fn late_record(folder: &Path) -> Option<Record> {
    let repo = find(folder).await.ok()?;
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    if own_kind(git_dir)? != "merge" {
        return None;
    }
    let sign = sign(git_dir, "merge", false)?;
    let head = head_commit(root).await?;
    // Read whole: a commit's id, one line for a merge of one commit.
    let theirs = std::fs::read_to_string(git_dir.join("MERGE_HEAD")).ok()?;
    let theirs = theirs.trim();
    if theirs.contains('\n') {
        return None;
    }
    // The name the sync merged and labelled their side with: the branch it follows, still where
    // it was merged from.
    let at = [
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{upstream}",
    ];
    let upstream = git(root, &at, LOCAL).await.ok()?;
    let upstream = upstream.trim();
    if crate::sync::tip(root, upstream).await.as_deref() != Some(theirs) {
        return None;
    }
    let args = ["merge-tree", "--write-tree", "-z", "HEAD", upstream];
    let (out, cut) = crate::run::head(root, &args, LOCAL, MERGE_TREE_MOST, &[1])
        .await
        .ok()?;
    if cut > 0 {
        return None;
    }
    let mut fields = out.split('\0');
    let tree = fields.next()?.trim();
    // Built once: each file in conflict and its stages (`U` and each stage's entry), a few.
    let mut conflicts: Vec<(String, String)> = Vec::new();
    for field in fields.by_ref() {
        if field.is_empty() {
            break;
        }
        let (stage, path) = field.split_once('\t')?;
        match conflicts.last_mut() {
            Some((p, e)) if p == path => {
                e.push(' ');
                e.push_str(stage);
            }
            // Owned: the record outlives git's output.
            _ => conflicts.push((path.to_string(), format!("U {stage}"))),
        }
    }
    let diff = ["diff-tree", "-r", "-z", "--no-renames", "HEAD", tree];
    let raw = git(root, &diff, LOCAL).await.ok()?;
    let mut entries = parse_entries(&raw, "");
    entries.retain(|(p, _)| !conflicts.iter().any(|(c, _)| c == p));
    // Built once: each file in conflict as a checkout writes it.
    let mut prints = Vec::with_capacity(conflicts.len());
    for (path, _) in &conflicts {
        // Allocated: the object's name, once a file in conflict.
        let print = checkout_print(root, &format!("{tree}:{path}")).await;
        // Cloned: the prints and the entries each keep the path.
        prints.push((path.clone(), print));
    }
    entries.extend(conflicts);
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    prints.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Some(Record {
        sign,
        head,
        entries,
        prints,
        ours: Vec::new(),
    })
}

/// What a checkout writes of `object` (`<tree-ish>:<path>`): its bytes through the repository's
/// filters (line ends, attributes), read as git writes them (an image, a file in Latin-1), a
/// piece at a time (a large file is never whole in memory); Absent when there is no such file.
pub(crate) async fn checkout_print(root: &Path, object: &str) -> Print {
    let args = ["cat-file", "--filters", object];
    let mut cmd = crate::run::command(root, &args, crate::run::Mode::Asked);
    // Its words are not read: an object that is not there says nothing more than its status.
    cmd.stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return Print::Absent;
    };
    let read = async {
        let print = Print::read_from(child.stdout.take()?).await.ok()?;
        child.wait().await.ok()?.success().then_some(print)
    };
    tokio::time::timeout(LOCAL, read)
        .await
        .ok()
        .flatten()
        .unwrap_or(Print::Absent)
}

/// Whether a file git follows in `folder`'s repository holds changes not staged (someone's work
/// in the tree, which a rebase does not go on over). Unread: taken as changed, so nothing of
/// theirs is gone over.
pub async fn unstaged(folder: &Path) -> bool {
    let Ok(repo) = find(folder).await else {
        return true;
    };
    // Its answer is its status: 1 when something differs.
    git(&repo.root, &["diff-files", "--quiet"], LOCAL)
        .await
        .is_err()
}
