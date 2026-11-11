//! A ChatGPT account in a folder of its own (`CODEX_HOME`, its login: `auth.json`) shares the
//! user's Codex setup: their `config.toml` (MCP servers, settings), instructions, hooks, rules,
//! skills and prompts, from the CLI's own folder. A second account then works like the first,
//! and each keeps its own login. Nothing is shared the other way but what Codex itself writes.
//!
//! Files are copied when the user's is newer (Codex may rewrite its copy: the newest wins);
//! folders are linked once, by a junction on Windows (which needs no rights, unlike a symbolic
//! link), by a symbolic link elsewhere. Codex's sessions and what it keeps of them are shared
//! whole (`SESSIONS`): a session one account opened goes on in another, with Smart-Compact off,
//! when the conversation changes account. The login (`auth.json`) and the caches stay each
//! account's own.

use std::io;
use std::path::Path;

/// The files shared: settings, instructions, hooks.
const FILES: [&str; 4] = [
    "config.toml",
    "AGENTS.md",
    "AGENTS.override.md",
    "hooks.json",
];

/// The folders whose entries are shared: the rules Codex runs commands by, the skills and
/// prompts it offers. The account keeps its own folder (Codex writes in it: its bundled skills
/// in `skills/.system`, a rule approved for good); each of the user's entries is linked or copied
/// in it, one Codex keeps hidden (`.system`) aside.
const DIRS: [&str; 3] = ["rules", "skills", "prompts"];

/// The folders shared whole, made in the user's folder first when Codex has not yet: its
/// sessions, those archived, its database of them, the shell states they start from, and the
/// locks that keep two processes from writing one session at once.
const SESSIONS: [&str; 5] = [
    "sessions",
    "archived_sessions",
    "sqlite",
    "shell_snapshots",
    "thread-writer-locks",
];

/// Brings into `home` what it shares of `from`; nothing when they are the same folder. Nothing
/// of the account's own is ever removed (a file the user no longer has may be Codex's own).
/// Errors are the first one met; what could be shared is shared all the same.
pub(crate) fn share(from: &Path, home: &Path) -> io::Result<()> {
    if same(from, home) {
        return Ok(());
    }
    std::fs::create_dir_all(home)?;
    let mut first: Option<io::Error> = None;
    let mut keep = |r: io::Result<()>| {
        if let Err(e) = r {
            first.get_or_insert(e);
        }
    };
    for name in FILES {
        keep(copy_if_newer(&from.join(name), &home.join(name)));
    }
    for name in SESSIONS {
        keep(share_whole(&from.join(name), &home.join(name)));
    }
    for name in DIRS {
        let (src, dst) = (from.join(name), home.join(name));
        let Ok(entries) = std::fs::read_dir(&src) else {
            continue;
        };
        keep(std::fs::create_dir_all(&dst));
        for entry in entries.flatten() {
            let file = entry.file_name();
            if file.to_string_lossy().starts_with('.') {
                continue;
            }
            let (src, dst) = (entry.path(), dst.join(&file));
            if src.is_dir() {
                // An entry of the account's own by that name stays its own.
                if std::fs::symlink_metadata(&dst).is_err() {
                    keep(link_dir(&src, &dst));
                }
            } else {
                keep(copy_if_newer(&src, &dst));
            }
        }
    }
    first.map_or(Ok(()), Err)
}

/// `src` linked as `dst`, made first when missing. An account's own folder by that name is
/// replaced while empty (Codex made it before the first share); one holding what that account
/// wrote stays its own, never lost.
fn share_whole(src: &Path, dst: &Path) -> io::Result<()> {
    std::fs::create_dir_all(src)?;
    match std::fs::symlink_metadata(dst) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => link_dir(src, dst),
        Err(e) => Err(e),
        // A link already (a junction reads as one too): left as it is.
        Ok(m) if m.file_type().is_symlink() || is_junction(dst) => Ok(()),
        Ok(m) if m.is_dir() && std::fs::read_dir(dst)?.next().is_none() => {
            std::fs::remove_dir(dst)?;
            link_dir(src, dst)
        }
        Ok(_) => Ok(()),
    }
}

/// Whether `path` is a junction (Windows: a folder whose target is elsewhere).
#[cfg(windows)]
fn is_junction(path: &Path) -> bool {
    std::fs::read_link(path).is_ok()
}

#[cfg(not(windows))]
fn is_junction(_path: &Path) -> bool {
    false
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// `src` over `dst` when `dst` is missing or older (through a file beside it, renamed over it:
/// a Codex starting meanwhile reads the old file or the new, never half of one); nothing when
/// `src` is not there.
fn copy_if_newer(src: &Path, dst: &Path) -> io::Result<()> {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified());
    match modified(src) {
        Ok(theirs) => {
            if modified(dst).is_ok_and(|ours| ours >= theirs) {
                return Ok(());
            }
            // The file beside it: its name with a suffix (a short path, once per copy).
            let mut next = dst.as_os_str().to_owned();
            next.push(".a1pa-new");
            std::fs::copy(src, &next)?;
            std::fs::rename(&next, dst)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
fn link_dir(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // `mklink /J` makes a junction without rights; cmd reads its own quoting, so the line is
    // given as is (a Windows path holds no `"`). Built once per folder linked.
    let line = format!("/C mklink /J \"{}\" \"{}\"", dst.display(), src.display());
    let out = std::process::Command::new("cmd.exe")
        .raw_arg(line)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        // What cmd said, for the log: a short line.
        let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(io::Error::other(format!("mklink /J: {said}")))
    }
}

#[cfg(unix)]
fn link_dir(src: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// A folder of the test's own, empty, gone with the test (a run leaves nothing in the
    /// system's temporary folder).
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl std::ops::Deref for Scratch {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    fn scratch(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("a1pa-codex-home-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    #[test]
    fn two_accounts_share_a_setup_and_keep_their_logins() {
        let dir = scratch("logins");
        let (user, second) = (dir.join("user"), dir.join("second"));
        fs::create_dir_all(user.join("rules")).unwrap();
        fs::write(
            user.join("config.toml"),
            "[mcp_servers.docs]\ncommand = \"docs\"\n",
        )
        .unwrap();
        fs::write(user.join("AGENTS.md"), "Be brief.").unwrap();
        fs::write(user.join("rules").join("default.rules"), "allow git").unwrap();
        fs::write(user.join("auth.json"), "user's login").unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("auth.json"), "second login").unwrap();

        share(&user, &second).unwrap();
        let read = |p: std::path::PathBuf| fs::read_to_string(p).unwrap();
        assert!(read(second.join("config.toml")).contains("mcp_servers.docs"));
        assert_eq!(read(second.join("AGENTS.md")), "Be brief.");
        assert_eq!(
            read(second.join("rules").join("default.rules")),
            "allow git"
        );
        assert_eq!(
            read(second.join("auth.json")),
            "second login",
            "its own login"
        );
        assert_eq!(read(user.join("auth.json")), "user's login");

        // A skill the user adds is there at once (its folder is linked); Codex's own skills stay
        // in the account's folder; a file the user removes is kept (it may be Codex's own).
        fs::create_dir_all(second.join("skills").join(".system")).unwrap();
        fs::create_dir_all(user.join("skills").join("review")).unwrap();
        share(&user, &second).unwrap();
        fs::write(
            user.join("skills").join("review").join("SKILL.md"),
            "Review.",
        )
        .unwrap();
        fs::remove_file(user.join("AGENTS.md")).unwrap();
        share(&user, &second).unwrap();
        assert_eq!(
            read(second.join("skills").join("review").join("SKILL.md")),
            "Review."
        );
        assert!(second.join("skills").join(".system").is_dir());
        assert!(
            !user.join("skills").join(".system").exists(),
            "nothing written back"
        );
        assert_eq!(read(second.join("AGENTS.md")), "Be brief.");
    }

    #[test]
    fn what_codex_wrote_last_is_kept_until_the_user_changes_theirs() {
        let dir = scratch("newest");
        let (user, second) = (dir.join("user"), dir.join("second"));
        fs::create_dir_all(&user).unwrap();
        fs::write(user.join("config.toml"), "model = \"a\"\n").unwrap();
        share(&user, &second).unwrap();
        let older = fs::metadata(user.join("config.toml"))
            .unwrap()
            .modified()
            .unwrap();
        let later = older + std::time::Duration::from_secs(60);
        let set = |p: &Path, at| {
            fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(at)
                .unwrap()
        };
        // Codex wrote its copy after the user's file: kept.
        fs::write(second.join("config.toml"), "model = \"a\"\n[projects]\n").unwrap();
        set(&second.join("config.toml"), later);
        share(&user, &second).unwrap();
        assert!(
            fs::read_to_string(second.join("config.toml"))
                .unwrap()
                .contains("[projects]")
        );
        // The user changed theirs since: theirs wins.
        fs::write(user.join("config.toml"), "model = \"b\"\n").unwrap();
        set(
            &user.join("config.toml"),
            later + std::time::Duration::from_secs(60),
        );
        share(&user, &second).unwrap();
        assert_eq!(
            fs::read_to_string(second.join("config.toml")).unwrap(),
            "model = \"b\"\n"
        );
    }

    /// The sessions are one store for every account: one an account wrote is there in the
    /// other's folder; an account's own sessions from before are never lost.
    #[test]
    fn the_sessions_are_shared_whole() {
        let dir = scratch("sessions");
        let (user, second, third) = (dir.join("user"), dir.join("second"), dir.join("third"));
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(second.join("sessions")).unwrap();
        fs::create_dir_all(third.join("sessions")).unwrap();
        fs::write(third.join("sessions").join("old.jsonl"), "third's").unwrap();
        share(&user, &second).unwrap();
        share(&user, &third).unwrap();
        fs::write(
            second.join("sessions").join("s1.jsonl"),
            "written by the second",
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(user.join("sessions").join("s1.jsonl")).unwrap(),
            "written by the second"
        );
        assert!(second.join("sqlite").is_dir() && user.join("sqlite").is_dir());
        assert_eq!(
            fs::read_to_string(third.join("sessions").join("old.jsonl")).unwrap(),
            "third's",
            "its own sessions stay"
        );
        // Shared again: nothing changes.
        share(&user, &second).unwrap();
        assert!(second.join("sessions").join("s1.jsonl").is_file());
    }

    #[test]
    fn the_users_own_folder_shares_nothing_with_itself() {
        let dir = scratch("itself");
        fs::write(dir.join("config.toml"), "x").unwrap();
        share(&dir, &dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join("config.toml")).unwrap(), "x");
    }
}
