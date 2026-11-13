//! The folder of Claude Code's `projects` that keeps a folder's automatic memory, as Claude Code
//! 2.1.322 names it (read in its installed binary, 2026-11-12; 2.1.323 the same): the memory is
//! keyed on the root of the git repository the folder's real path is in, the main working copy's
//! for a linked one, else on that real path itself; that path, each UTF-16 unit but an ASCII letter
//! or digit made a dash, is the name; past 200 units, the first 200, a dash, and the path's hash in
//! base 36. The checks of its Windows build on a linked copy's files are followed, but for the
//! links it looks into along their paths. What moves the memory elsewhere (`autoMemoryDirectory` in its settings, a name forced
//! by `CLAUDE_CODE_PROJECT_DIR_NAME`, a memory folder of its own by variable) is not followed: the
//! default place only.

use std::path::{Component, Path, PathBuf};

/// The most UTF-16 units of a name before it is cut and its hash added.
const MOST: usize = 200;

/// The name of the folder Claude Code keeps `folder`'s automatic memory under, in its `projects`
/// (`D:\AlpaaChat` is `D--AlpaaChat`, and so is any folder inside that repository).
pub fn claude_project(folder: &Path) -> String {
    name(&memory_root(folder))
}

/// The name Claude Code gives the path `root`, read as UTF-16 units, as it reads a string.
fn name(root: &Path) -> String {
    // Borrowed but for a path that is not UTF-8, which Claude Code would not have either.
    let text = root.to_string_lossy();
    let dash = |u: u16| match char::from_u32(u32::from(u)) {
        Some(c) if c.is_ascii_alphanumeric() => c,
        _ => '-',
    };
    // Allocated: the name, a few hundred bytes, once per folder.
    let mut out: String = text.encode_utf16().take(MOST).map(dash).collect();
    if text.encode_utf16().nth(MOST).is_some() {
        out.push('-');
        push_base36(&mut out, u64::from(hash(&text).unsigned_abs()));
    }
    out
}

/// A string's hash as Claude Code makes it: each UTF-16 unit added to 31 times the hash so far,
/// in 32 bits.
fn hash(text: &str) -> i32 {
    text.encode_utf16()
        .fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(i32::from(u)))
}

/// Writes `n` in base 36, its letters small, at the end of `out`.
fn push_base36(out: &mut String, mut n: u64) {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    // A u64 takes 13 digits at most, written from the last.
    let mut digits = [0u8; 13];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = DIGITS[(n % 36) as usize];
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.extend(digits[at..].iter().map(|d| char::from(*d)));
}

/// The folder Claude Code keys `folder`'s memory on: the first folder up from its real path with a
/// `.git` (a folder or a file, followed when a link), the main working copy's root when it is a
/// linked one, else that real path.
fn memory_root(folder: &Path) -> PathBuf {
    let start = real(folder).unwrap_or_else(|| {
        // Owned: a folder gone keeps its own path, made absolute.
        resolve(&std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf()))
    });
    let mut at = start.as_path();
    loop {
        // Allocated: a path per folder up, a few.
        let git = at.join(".git");
        if git.is_dir() || git.is_file() {
            // Owned: the root outlives the walk.
            return main_root(at).unwrap_or_else(|| at.to_path_buf());
        }
        match at.parent() {
            Some(up) => at = up,
            None => return start,
        }
    }
}

/// The real path of `p` (its links followed, its letters as the disk keeps them), as Claude Code
/// takes its working folder, without the prefix Windows gives a path made so.
fn real(p: &Path) -> Option<PathBuf> {
    let got = std::fs::canonicalize(p).ok()?;
    let text = got.to_string_lossy();
    // Owned: the path without its prefix, once per folder.
    Some(if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        got
    })
}

/// The root of the main working copy of `root`, a linked one (its `.git` a file naming its own
/// folder in the main repository's `worktrees`, which names it back); None when it is no such one,
/// or when what it names is a path Claude Code does not follow (`kept`), or a link where it wants
/// a plain file.
fn main_root(root: &Path) -> Option<PathBuf> {
    // Owned: each file's text, a line, read once.
    let read = |p: &Path| {
        let plain = std::fs::symlink_metadata(p).ok()?.is_file();
        plain.then(|| std::fs::read_to_string(p).ok()).flatten()
    };
    let pointer = std::fs::read_to_string(root.join(".git")).ok()?;
    let own = trim(trim(&pointer).strip_prefix("gitdir:")?);
    // Allocated, as each path below: a few, once per folder in a linked copy.
    let own_dir = resolve(&root.join(own));
    if !kept(own, &own_dir, root) {
        return None;
    }
    let common = read(&own_dir.join("commondir"))?;
    let common = trim(&common);
    let main = resolve(&own_dir.join(common));
    // Its own folder's server, not the copy's: what names it.
    if !kept(common, &main, &own_dir) || own_dir.parent()? != main.join("worktrees") {
        return None;
    }
    let back = read(&own_dir.join("gitdir"))?;
    let back = trim(&back);
    let back_path = resolve(&own_dir.join(back));
    if !kept(back, &back_path, root) {
        return None;
    }
    // Where a path takes slashes only, a backslash in one is refused (the back pointer as written).
    let slashed = |p: &Path| p.to_string_lossy().contains('\\');
    if cfg!(not(windows))
        && (back.contains('\\')
            || [root, own_dir.as_path(), main.as_path()]
                .iter()
                .any(|p| slashed(p)))
    {
        return None;
    }
    let real_of = |p: &Path| std::fs::canonicalize(p).ok();
    if real_of(&back_path)? != real_of(root)?.join(".git") {
        return None;
    }
    if main.file_name()? != ".git" {
        // A bare repository: its own folder, unless it has a `.git` of its own.
        return (!main.join(".git").exists()).then_some(main);
    }
    main.parent().map(Path::to_path_buf)
}

/// Whether Claude Code follows `said`, a path a file of the folder `root` names (`resolved`
/// against it): a network path only on that folder's own server, never a device path nor one with
/// a `.` or `..` step.
fn kept(said: &str, resolved: &Path, root: &Path) -> bool {
    // Borrowed but for a path that is not UTF-8.
    let (resolved, root) = (resolved.to_string_lossy(), root.to_string_lossy());
    [said, &resolved]
        .iter()
        .all(|p| !network(p) || (!device(p) && !dotted(p) && same(server(p), server(&root))))
}

/// Whether `p` starts with two separators, or is an object path (`\\??\`): a network or device
/// path.
fn network(p: &str) -> bool {
    p.chars()
        .take(2)
        .filter(|c| matches!(c, '/' | '\\'))
        .count()
        == 2
        || object(p)
}

/// Whether `p` is an object path (`\\??\…`).
fn object(p: &str) -> bool {
    let mut parts = p.split(['/', '\\']);
    parts.next() == Some("") && parts.next() == Some("??") && parts.next().is_some()
}

/// Whether `p`, a network path, is a device one (`\\?\`, `\\.\`, their network form too, an
/// object path).
fn device(p: &str) -> bool {
    object(p) || matches!(p.split(['/', '\\']).nth(2), Some("?" | "."))
}

/// `t` without the white space around it, as JavaScript trims (a byte order mark too).
fn trim(t: &str) -> &str {
    t.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Whether `p` has a step of dots (`.`, `..`, with dots or spaces after).
fn dotted(p: &str) -> bool {
    p.split(['/', '\\'])
        .any(|s| s.starts_with('.') && s.trim_end_matches(['.', ' ']).is_empty())
}

/// Whether two servers are the same one (both named, their letters compared without case).
fn same(a: Option<&str>, b: Option<&str>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// The server a network path names, compared without case; None for another path.
fn server(p: &str) -> Option<&str> {
    network(p).then(|| p.split(['/', '\\']).nth(2)).flatten()
}

/// `p` with its `.` and `..` taken out by name and its separators the system's, as Claude Code's
/// own paths are made.
fn resolve(p: &Path) -> PathBuf {
    // Allocated: the path, once per step.
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names Claude Code 2.1.322 gives these paths (its own two functions, run on them).
    #[test]
    fn names_as_claude_code_gives_them() {
        assert_eq!(name(Path::new("D:\\AlpaaChat")), "D--AlpaaChat");
        assert_eq!(
            name(Path::new("D:\\x\u{20000}y")),
            "D--x--y",
            "two units, two dashes"
        );
        let long = format!(
            "D:\\a1pa-data\\worktrees\\{}end",
            "deep-folder-name-".repeat(12)
        );
        let got = name(Path::new(&long));
        assert!(got.ends_with("-deep-fo-7wizyh"), "{got}");
        assert_eq!(got.len(), 207);
        let accents = format!("C:\\Users\\Alpa\\{}", "\u{e9}t\u{e9}-".repeat(70));
        let got = name(Path::new(&accents));
        assert!(got.starts_with("C--Users-Alpa--t---t-"), "{got}");
        assert!(got.ends_with("-3d4kg1"), "{got}");
        let mut most = String::new();
        push_base36(&mut most, 1 << 31);
        assert_eq!(most, "zik0zk", "the hash i32::MIN gives");
    }

    #[test]
    fn the_memory_is_keyed_on_the_repository_and_its_main_working_copy() {
        let tmp = tempfile::tempdir().expect("a folder");
        let base = real(tmp.path()).expect("its real path");
        let repo = base.join("repo");
        let sub = repo.join("crates").join("ui");
        let own = repo.join(".git").join("worktrees").join("wt");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(memory_root(&sub), repo, "a folder inside the repository");
        // A linked working copy, as git writes it.
        let wt = base.join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let slashed = |p: &Path| p.display().to_string().replace('\\', "/");
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", slashed(&own))).unwrap();
        std::fs::write(own.join("commondir"), "../..\n").unwrap();
        std::fs::write(
            own.join("gitdir"),
            format!("{}\n", slashed(&wt.join(".git"))),
        )
        .unwrap();
        assert_eq!(
            memory_root(&wt),
            repo,
            "a linked working copy: the main one"
        );
        // One that its repository does not name back: its own folder.
        std::fs::write(own.join("gitdir"), "elsewhere/.git\n").unwrap();
        assert_eq!(memory_root(&wt), wt);
    }
}
