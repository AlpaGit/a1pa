//! An account in a folder of its own (`CODEX_HOME`, `CLAUDE_CONFIG_DIR`) shares the user's setup
//! of its CLI, from the CLI's own folder: for Codex their `config.toml` (MCP servers, settings),
//! instructions, hooks, rules, skills and prompts; for Claude Code their settings (hooks,
//! permissions, plugins turned on), `CLAUDE.md`, subagents, commands, skills, output styles,
//! rules and plugins. Every account then works like the user's own CLI, and each keeps its own
//! login. Nothing is shared the other way but what the CLI itself writes.
//!
//! Files are copied when the user's is newer (the CLI may rewrite its copy: the newest wins);
//! folders are linked once, by a junction on Windows (which needs no rights, unlike a symbolic
//! link), by a symbolic link elsewhere. Codex's sessions and what it keeps of them are shared
//! whole (`CODEX.whole`), and so are Claude Code's (`CLAUDE_SESSIONS`): a session one account
//! opened goes on in another, when the conversation changes account. An
//! account whose folder held Claude Code sessions of its own before moves them into the shared
//! store once, at a1pa's start (`join_claude_sessions`). The login (`auth.json`, `.credentials.json`),
//! Claude Code's own state (`.claude.json`: the account it is signed in as, its MCP servers of
//! the user's scope) and the caches stay each account's own: a1pa never reads nor copies them.

use std::io;
use std::path::Path;

mod erase;
mod sessions;

pub use erase::erase_claude_sessions;
pub use sessions::{Joined, join_claude_sessions};

/// What an account in a folder of its own shares of its CLI's own folder.
pub(crate) struct Setup {
    /// The files shared, copied when the user's is newer.
    files: &'static [&'static str],
    /// The folders whose entries are shared. The account keeps its own folder (the CLI writes
    /// in it: Codex's bundled skills in `skills/.system`, a rule approved for good); each of the
    /// user's entries is linked or copied in it, one the CLI keeps hidden (a dot first) aside.
    dirs: &'static [&'static str],
    /// The folders shared whole, made in the user's folder first when the CLI has not yet.
    whole: &'static [&'static str],
}

/// Codex: its settings, instructions and hooks; the rules it runs commands by, the skills and
/// prompts it offers; and whole, its sessions, those archived, its database of them, the shell
/// states they start from, and the locks that keep two processes from writing one session at
/// once.
pub(crate) const CODEX: Setup = Setup {
    files: &[
        "config.toml",
        "AGENTS.md",
        "AGENTS.override.md",
        "hooks.json",
    ],
    dirs: &["rules", "skills", "prompts"],
    whole: &[
        "sessions",
        "archived_sessions",
        "sqlite",
        "shell_snapshots",
        "thread-writer-locks",
    ],
};

/// Antigravity's CLI (agy), its Gemini folder (`~/.gemini`): the user's global rules, the MCP
/// servers and settings it reads (the plugins turned on), and the skills, plugins and workflows
/// it loads. Its file token (`antigravity-cli/antigravity-oauth-token`), sessions, caches and
/// agents (`config/agents`, where a1pa writes its own) stay per-account and are never shared.
pub(crate) const ANTIGRAVITY: Setup = Setup {
    files: &["GEMINI.md", "config/mcp_config.json", "config/config.json"],
    dirs: &[
        "config/skills",
        "config/plugins",
        "config/workflows",
        "config/global_workflows",
    ],
    whole: &[],
};

/// Claude Code: its settings and the user's instructions; the subagents, commands, skills,
/// output styles and rules it loads, and the plugins the settings turn on. Its sessions are
/// shared apart (`CLAUDE_SESSIONS`), for every call that keeps one, a chat's too.
pub(crate) const CLAUDE: Setup = Setup {
    files: &["settings.json", "CLAUDE.md"],
    dirs: &[
        "agents",
        "commands",
        "skills",
        "output-styles",
        "rules",
        "plugins",
    ],
    whole: &[],
};

/// Claude Code's sessions, whole: `projects`, where each is kept (`<project>/<id>.jsonl`, and its
/// subagents, tool results and MCP tasks in `<project>/<id>/`, with the project's own memory).
/// What else it keeps of a session stays the account's: `sessions` (the processes running now),
/// `session-env`, `file-history` (checkpoints a1pa never rewinds), `tasks`, `shell-snapshots`.
pub(crate) const CLAUDE_SESSIONS: Setup = Setup {
    files: &[],
    dirs: &[],
    whole: &["projects"],
};

/// Brings into `home` what it shares of `from`, as `setup` says; nothing when they are the same
/// folder. Nothing of the account's own is ever removed (a file the user no longer has may be
/// the CLI's own). Errors are the first one met; what could be shared is shared all the same.
pub(crate) fn share(from: &Path, home: &Path, setup: &Setup) -> io::Result<()> {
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
    for name in setup.files {
        keep(copy_if_newer(&from.join(name), &home.join(name)));
    }
    for name in setup.whole {
        keep(share_whole(&from.join(name), &home.join(name)));
    }
    for name in setup.dirs {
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
            // A file a setup names in a folder of its own (`config/...`): the folder made first,
            // only for a file there is to copy.
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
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

    use super::*;

    #[test]
    fn two_accounts_share_a_setup_and_keep_their_logins() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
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

        share(&user, &second, &CODEX).unwrap();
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
        share(&user, &second, &CODEX).unwrap();
        fs::write(
            user.join("skills").join("review").join("SKILL.md"),
            "Review.",
        )
        .unwrap();
        fs::remove_file(user.join("AGENTS.md")).unwrap();
        share(&user, &second, &CODEX).unwrap();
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
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let (user, second) = (dir.join("user"), dir.join("second"));
        fs::create_dir_all(&user).unwrap();
        fs::write(user.join("config.toml"), "model = \"a\"\n").unwrap();
        share(&user, &second, &CODEX).unwrap();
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
        share(&user, &second, &CODEX).unwrap();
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
        share(&user, &second, &CODEX).unwrap();
        assert_eq!(
            fs::read_to_string(second.join("config.toml")).unwrap(),
            "model = \"b\"\n"
        );
    }

    /// The sessions are one store for every account: one an account wrote is there in the
    /// other's folder; an account's own sessions from before are never lost.
    #[test]
    fn the_sessions_are_shared_whole() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let (user, second, third) = (dir.join("user"), dir.join("second"), dir.join("third"));
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(second.join("sessions")).unwrap();
        fs::create_dir_all(third.join("sessions")).unwrap();
        fs::write(third.join("sessions").join("old.jsonl"), "third's").unwrap();
        share(&user, &second, &CODEX).unwrap();
        share(&user, &third, &CODEX).unwrap();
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
        share(&user, &second, &CODEX).unwrap();
        assert!(second.join("sessions").join("s1.jsonl").is_file());
    }

    /// A Claude account in its own folder loads the user's settings, instructions and skills,
    /// and stays signed in as itself: their sign-in and Claude Code's own state never come.
    #[test]
    fn a_claude_account_shares_the_setup_never_the_sign_in() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let (user, own) = (dir.join("user"), dir.join("own"));
        fs::create_dir_all(user.join("skills").join("review")).unwrap();
        fs::write(user.join("settings.json"), "{\"hooks\":{}}").unwrap();
        fs::write(user.join("CLAUDE.md"), "Be brief.").unwrap();
        fs::write(user.join(".credentials.json"), "user's login").unwrap();
        fs::write(user.join(".claude.json"), "user's account").unwrap();
        share(&user, &own, &CLAUDE).unwrap();
        let read = |p: std::path::PathBuf| fs::read_to_string(p).unwrap();
        assert_eq!(read(own.join("settings.json")), "{\"hooks\":{}}");
        assert_eq!(read(own.join("CLAUDE.md")), "Be brief.");
        assert!(own.join("skills").join("review").is_dir());
        assert!(!own.join(".credentials.json").exists());
        assert!(!own.join(".claude.json").exists());
        assert!(!own.join("projects").exists(), "its sessions are its own");
    }

    /// A file a setup names inside a folder reaches a home that has no such folder yet; one the
    /// user does not have makes no folder.
    #[test]
    fn a_file_in_a_folder_is_shared_into_a_home_without_it() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let (user, own) = (dir.join("user"), dir.join("own"));
        fs::create_dir_all(user.join("config")).unwrap();
        fs::write(user.join("config").join("mcp.json"), "{}").unwrap();
        let setup = Setup {
            files: &["config/mcp.json", "rules/global.md"],
            dirs: &[],
            whole: &[],
        };
        share(&user, &own, &setup).unwrap();
        assert_eq!(
            fs::read_to_string(own.join("config").join("mcp.json")).unwrap(),
            "{}"
        );
        assert!(!own.join("rules").exists());
    }

    #[test]
    fn the_users_own_folder_shares_nothing_with_itself() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        fs::write(dir.join("config.toml"), "x").unwrap();
        share(dir, dir, &CODEX).unwrap();
        assert_eq!(fs::read_to_string(dir.join("config.toml")).unwrap(), "x");
    }
}
