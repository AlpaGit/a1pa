//! A Google account through Google's own Antigravity CLI (`agy`), driven over the Agent Client
//! Protocol like any agent, with what a1pa's memory needs on top (docs/CONNECTORS.md §1.7).
//!
//! - Each Google account has its own Gemini folder (`--gemini-dir` / `--gemini_dir`): agy's
//!   sessions, logs, OAuth token and a1pa's agents stay out of the user's `~/.gemini`, whose setup
//!   is shared into it (read, never written). Setting `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1`
//!   (`FILE_TOKEN_STORAGE_ENV`) keeps agy's sign-in in
//!   `<dir>/antigravity-cli/antigravity-oauth-token` instead of the OS keyring, so multiple Google
//!   accounts run concurrently without colliding with each other or the user's terminal `agy`.
//! - A temporary call runs one of a1pa's agents (`Role`): no prompt of agy's own
//!   (`excludeDefaultComponents`, an empty body), our system prompt word for word in the
//!   session's opening (`_meta.antigravity.systemPrompt.append`), agy's working tools without
//!   its subagents, and the memory's tools from the MCP server the session names (`a1pa`).
//!   Measured with agy 1.5.13 on 2026-11-21: the model then sees our prompt alone, verbatim,
//!   where an agent's body would have its `#` titles turned into tags.
//! - Each session leaves its history in the folder (about 400 KB): forgotten once no call goes
//!   on with it; a conversation keeps its native session.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

pub use super::quota::{QUOTA_GROUPS, quota_group, read_quota};

/// The program's name, as its installer puts it on the machine.
pub const PROGRAM: &str = "agy";

/// Forces agy's OAuth token storage into `<gemini-dir>/antigravity-cli/antigravity-oauth-token`
/// instead of the OS keyring, so each Google account's folder keeps an independent sign-in
/// (agy 1.5.17, accepts `"1"` or `"true"`).
pub const FILE_TOKEN_STORAGE_ENV: &str = "AGY_CLI_FORCE_FILE_TOKEN_STORAGE";

/// The official installer, as Google's page gives it (antigravity.google/cli, read 2026-11-21):
/// it puts `agy` in `%LOCALAPPDATA%\agy\bin` (`~/.local/bin` elsewhere).
pub const INSTALL: &str = if cfg!(windows) {
    "irm https://antigravity.google/cli/install.ps1 | iex"
} else {
    "curl -fsSL https://antigravity.google/cli/install.sh | bash"
};

/// agy's working tools, as its own agent names them (agy 1.5.13), without the subagents'
/// (`invoke_subagent`, `define_subagent`, `manage_subagents`, `swarm`, `run_workflow`:
/// docs/CONNECTORS.md §6.2), nor `schedule` and `send_message`, which wake or reach a session
/// that ends with its call. Macros, so each agent's text is one constant (`concat!`).
macro_rules! tools {
    () => {
        "tools:\n  - read_file\n  - run_command\n  - write_file\n  - edit_file\n  \
         - search_web\n  - generate_image\n  - manage_task\n  - ask_question\n"
    };
}

macro_rules! head {
    () => {
        "---\nmainAgent: true\nsubagent: false\nexcludeDefaultComponents: true\n"
    };
}

/// Which of a1pa's agents a call runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// A turn, with the memory's tools.
    Turn,
    /// A turn without the MCP server (it could not start): agy's tools only.
    Solo,
    /// An auxiliary call: no tools at all.
    Bare,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Turn => "a1pa",
            Role::Solo => "a1pa-solo",
            Role::Bare => "a1pa-bare",
        }
    }

    /// Its file in `config/agents`.
    fn file_name(self) -> &'static str {
        match self {
            Role::Turn => "a1pa.md",
            Role::Solo => "a1pa-solo.md",
            Role::Bare => "a1pa-bare.md",
        }
    }

    /// Its file's text up to its MCP servers (`file`): the frontmatter, no body (the system
    /// prompt comes with the session).
    fn head(self) -> &'static str {
        match self {
            Role::Turn => concat!(
                head!(),
                "name: a1pa\ndescription: a1pa's turns, with its memory's tools.\n",
                tools!(),
                "mcpServers:\n  - name: a1pa\n"
            ),
            Role::Solo => concat!(
                head!(),
                "name: a1pa-solo\ndescription: a1pa's turns.\n",
                tools!()
            ),
            Role::Bare => concat!(
                head!(),
                "name: a1pa-bare\ndescription: a1pa's auxiliary calls.\n",
                "tools: []\n"
            ),
        }
    }
}

/// An agent's file: its head, then the user's MCP servers (`servers`) for a turn, which agy
/// offers an agent only when it names them (agy 1.5.13, through `call_mcp_tool`).
fn file(role: Role, servers: &[String]) -> String {
    // Allocated: a few hundred bytes, written when the user's servers change.
    let mut f = String::with_capacity(role.head().len() + 32 * servers.len() + 16);
    f.push_str(role.head());
    if role != Role::Bare && !servers.is_empty() {
        if role == Role::Solo {
            f.push_str("mcpServers:\n");
        }
        for name in servers {
            f.push_str("  - name: ");
            f.push_str(name);
            f.push('\n');
        }
    }
    f.push_str("---\n");
    f
}

/// A Google account's folders: a1pa's own Gemini folder agy runs in (`dir`), and the user's
/// (`user`, `~/.gemini`), whose setup it shares; None: nothing of the user's is shared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Antigravity {
    pub dir: PathBuf,
    pub user: Option<PathBuf>,
}

/// The folders this process prepared, with the user's MCP servers their agents name, behind
/// one lock: a preparation at a time, so no call starts agy on an agent file another one is
/// writing.
static READY: OnceLock<tokio::sync::Mutex<Vec<Prepared>>> = OnceLock::new();

/// A folder this process prepared, and the user's MCP servers its agents name.
type Prepared = (PathBuf, Vec<String>);

/// Before each call: brings in the user's setup (`share`), writes a1pa's agents where they
/// differ (each file replaced whole: on a folder's first call, then when the user's MCP servers
/// change), and removes the sessions no call or conversation has any more (`ledger`).
pub(crate) async fn prepare(agy: &Antigravity) -> std::io::Result<()> {
    let ready = READY.get_or_init(|| tokio::sync::Mutex::new(Vec::new()));
    let mut ready = ready.lock().await;
    // Taken out while the folder is prepared, put back with what its agents name: a failure
    // leaves it out, so the next call writes them again.
    let before = ready
        .iter()
        .position(|(d, _)| *d == agy.dir)
        .map(|k| ready.swap_remove(k).1);
    // Owned: the blocking task outlives these borrows; the list keeps the folder.
    let (dir, user) = (agy.dir.clone(), agy.user.clone());
    let done = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        if let Some(user) = &user {
            share(user, &dir);
        }
        let servers = user_servers(&dir);
        if before.as_ref() != Some(&servers) {
            write_agents(&dir, &servers)?;
        }
        super::ledger::sweep(&dir);
        Ok((dir, servers))
    })
    .await
    .map_err(std::io::Error::other)??;
    ready.push(done);
    Ok(())
}

/// The user's setup of agy, from their Gemini folder `user` into a1pa's `dir`
/// (`cli::home::ANTIGRAVITY`): never a word written back. What could not be shared is logged;
/// the call goes on with what is there.
fn share(user: &Path, dir: &Path) {
    if let Err(e) = crate::cli::home::share(user, dir, &crate::cli::home::ANTIGRAVITY) {
        tracing::debug!("agy: sharing the user's setup: {e}");
    }
}

/// The names of the MCP servers in `dir`'s `config/mcp_config.json` (the user's, shared), in
/// the file's order of names; those a frontmatter could not hold as they are (or a1pa's own
/// name) left out.
fn user_servers(dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read(dir.join("config").join("mcp_config.json")) else {
        return Vec::new();
    };
    let Ok(config) = serde_json::from_slice::<serde_json::Value>(&text) else {
        tracing::debug!("agy: the user's mcp_config.json is not JSON");
        return Vec::new();
    };
    let plain = |n: &str| {
        !n.is_empty()
            && n != "a1pa"
            && n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    config["mcpServers"]
        .as_object()
        .into_iter()
        .flat_map(|servers| servers.keys())
        .filter(|n| plain(n))
        // Owned: the names outlive the parsed file, kept to tell a change.
        .cloned()
        .collect()
}

/// a1pa's agents in `dir`, each written to a file of its own then put in place, where it differs.
fn write_agents(dir: &Path, servers: &[String]) -> std::io::Result<()> {
    // Allocated: the folder's and each file's paths, once per process and folder.
    let agents = dir.join("config").join("agents");
    std::fs::create_dir_all(&agents)?;
    for role in [Role::Turn, Role::Solo, Role::Bare] {
        let path = agents.join(role.file_name());
        let want = file(role, servers);
        if std::fs::read(&path).ok().as_deref() == Some(want.as_bytes()) {
            continue;
        }
        // agy reads `*.md` only: the file is whole once it has its name.
        let part = path.with_extension("md.part");
        std::fs::write(&part, want)?;
        std::fs::rename(&part, &path)?;
    }
    Ok(())
}

/// The arguments that start agy's ACP server in `dir`, running `role` (None: agy's own agent,
/// for a conversation that keeps its session).
pub(crate) fn args(dir: &Path, role: Option<Role>) -> Vec<&OsStr> {
    // Allocated: a handful of borrowed words, once per call (a fixed array would need two
    // shapes, with and without the agent).
    let mut out: Vec<&OsStr> = vec![
        OsStr::new("acp"),
        OsStr::new("--gemini-dir"),
        dir.as_os_str(),
    ];
    if let Some(role) = role {
        out.push(OsStr::new("--agent"));
        out.push(OsStr::new(role.name()));
    }
    out
}

/// The arguments of agy's own sign-in (the browser opens, then it exits).
pub fn login_args(dir: &Path) -> Vec<&OsStr> {
    // Allocated: four borrowed words, once per sign-in.
    vec![
        OsStr::new("acp"),
        OsStr::new("--login"),
        OsStr::new("--gemini-dir"),
        dir.as_os_str(),
    ]
}

/// Where agy keeps session `id` in `dir`: its database with SQLite's side files, its artifacts
/// and its notes. None for an id that is not one of its own (a session id is a UUID: nothing
/// that could lead out of the folder).
pub(super) fn kept(dir: &Path, id: &str) -> Option<[PathBuf; 6]> {
    let uuid = id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if !uuid {
        return None;
    }
    // Allocated: the six paths of a session, once per call that forgets one.
    let app = dir.join("antigravity-cli");
    let db = |end: &str| app.join("conversations").join(format!("{id}.db{end}"));
    Some([
        db(""),
        db("-wal"),
        db("-shm"),
        db("-journal"),
        app.join("brain").join(id),
        app.join("annotations").join(format!("{id}.pbtxt")),
    ])
}

/// How long a session's files are tried again while the process that held them lets go (on
/// Windows, a file still open can't be removed), and how often.
const LETTING_GO: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_millis(100);

/// Forgets session `id` of a1pa's temporary agent: its history is
/// a1pa's journal, never agy's. One agy keeps for a conversation stays.
pub(crate) async fn forget(dir: &Path, id: &str) {
    // Owned: the blocking task outlives these borrows.
    let (dir, id) = (dir.to_path_buf(), id.to_string());
    let gone = tokio::task::spawn_blocking(move || {
        let gone = remove(&dir, &id, LETTING_GO);
        super::ledger::settled(&dir, &id, gone);
    })
    .await;
    if let Err(e) = gone {
        tracing::debug!("agy: forgetting a session: {e}");
    }
}

/// Removes session `id`'s files, trying again for `patience` while a process lets them go;
/// whether they are gone (what stays waits in the `ledger` for the next call).
pub(super) fn remove(dir: &Path, id: &str, patience: Duration) -> bool {
    let Some(paths) = kept(dir, id) else {
        return true;
    };
    let start = std::time::Instant::now();
    // Which of the paths are still there.
    let mut there = [true; 6];
    loop {
        for (p, there) in paths.iter().zip(&mut there).filter(|(_, t)| **t) {
            // A session's artifacts (an image `generate_image` made) are the user's: its
            // folder goes only while it holds no file.
            let done = if p.is_dir() && holds_files(p) {
                Ok(())
            } else if p.is_dir() {
                std::fs::remove_dir_all(p)
            } else {
                std::fs::remove_file(p)
            };
            *there = match done {
                Ok(()) => false,
                Err(e) => e.kind() != std::io::ErrorKind::NotFound,
            };
        }
        let left = there.iter().filter(|t| **t).count();
        if left == 0 || start.elapsed() >= patience {
            break;
        }
        std::thread::sleep(AGAIN);
    }
    let left = there.iter().filter(|t| **t).count();
    if left > 0 {
        tracing::debug!("agy: {left} file(s) of a session stay until the next call");
    } else {
        // Its files gone, no agy runs it: its line in agy's list of sessions goes too.
        super::summaries::forget(dir, id);
    }
    left == 0
}

/// Erases session `id` of account folder `dir` for good: the conversation of a1pa's it served is
/// deleted for good (the engine's `purge`), its artifacts with it (the user deleted what they
/// belong to), then its line in agy's list. Whether nothing of it stays.
pub fn erase(dir: &Path, id: &str) -> bool {
    let Some(paths) = kept(dir, id) else {
        return true;
    };
    let mut left = 0;
    for p in &paths {
        let done = if p.is_dir() {
            std::fs::remove_dir_all(p)
        } else {
            std::fs::remove_file(p)
        };
        if let Err(e) = done
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!("agy: erasing a session: {e}");
            left += 1;
        }
    }
    if left == 0 {
        super::summaries::forget(dir, id);
    }
    left == 0
}

/// Whether folder `dir` holds a file, in it or below it.
fn holds_files(dir: &Path) -> bool {
    let Ok(list) = std::fs::read_dir(dir) else {
        return false;
    };
    // A path built only for a folder to look into, from the entry's own type (no stat).
    list.flatten()
        .any(|e| !e.file_type().is_ok_and(|t| t.is_dir()) || holds_files(&e.path()))
}

/// agy where its installer puts it, when it is not on the PATH (an app started before the
/// install keeps its PATH).
pub fn installed() -> Option<PathBuf> {
    // Allocated: one path, once per look for the program (a check, a call's start).
    let p = if cfg!(windows) {
        PathBuf::from(crate::platform::env_var("LOCALAPPDATA")?)
            .join("agy")
            .join("bin")
            .join("agy.exe")
    } else {
        std::env::home_dir()?
            .join(".local")
            .join("bin")
            .join(PROGRAM)
    };
    p.is_file().then_some(p)
}

/// A model's context window as its maker documents it: Google's for the Gemini models
/// (`google::gemini_model`), Anthropic's for the Claude models agy offers. None: not known.
pub(crate) fn context(model: &str) -> Option<u64> {
    crate::google::gemini_model(model)
        .map(|g| g.model.context)
        .or_else(|| {
            crate::models::ANTHROPIC
                .iter()
                .find(|m| m.id == model)
                .map(|m| m.context)
        })
}

/// The plan a session's opening names (`_meta.antigravity.tier.name`: "Google AI Pro").
pub(crate) fn plan(session: &serde_json::Value) -> Option<String> {
    session["_meta"]["antigravity"]["tier"]["name"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        // Owned: the usage book keeps the plan's name past the session's answer.
        .map(str::to_string)
}

/// Whether a reply is agy's own failure, which it writes as the reply's text and ends as a
/// turn, after a warning sign (U+26A0: "failed to construct executor: ..."): its words then fail
/// the call.
pub(crate) fn failure(reply: &str) -> Option<&str> {
    let t = reply.trim();
    t.strip_prefix(crate::classify::AGY_WARNING).map(str::trim)
}

/// The heading the ACP server of Antigravity's IDE extension opens its plan's limit with, and the
/// sentence that follows it, before when the limit lifts (its `quota_errors`, server 1.5.2, read
/// 2026-11-25): "Your limit will reset in 5 days, 6 hours." or "... reset on <a time> UTC.".
const LIMIT_HEADING: &str = "Usage Limit Reached";
const LIMIT_BODY: &str = "You have reached your current quota for this period.";

/// The longest such reply: past it, a reply that opens so is the model's own.
const LIMIT_MAX: usize = 512;

/// Whether a whole reply is Antigravity's word that the plan is at its limit, which its ACP
/// server writes as the reply of a turn it ends well: the heading on a line of its own, then the
/// sentence, then when it lifts. Its words then (without the heading) fail the call, a plan's
/// limit. Only that whole form: a reply of the model's that speaks of quotas stays its reply.
pub(crate) fn limit(reply: &str) -> Option<&str> {
    let t = reply.trim();
    if t.len() > LIMIT_MAX {
        return None;
    }
    let (head, body) = t.split_once('\n')?;
    if !head.trim().eq_ignore_ascii_case(LIMIT_HEADING) {
        return None;
    }
    let body = body.trim();
    body.get(..LIMIT_BODY.len())
        .is_some_and(|b| b.eq_ignore_ascii_case(LIMIT_BODY))
        .then_some(body)
}

/// Whether a reply being written may still turn out to be one of those (`failure`, `limit`):
/// held unshown until it no longer may, or the turn ends, so that neither is ever shown nor
/// logged as the model's.
pub(crate) fn may_fail(reply: &str) -> bool {
    let t = reply.trim_start();
    if t.is_empty() || t.starts_with(crate::classify::AGY_WARNING) {
        return true;
    }
    if t.len() > LIMIT_MAX {
        return false;
    }
    // The heading so far, or the heading and what may follow it.
    let n = t.len().min(LIMIT_HEADING.len());
    t.get(..n)
        .is_some_and(|said| said.eq_ignore_ascii_case(&LIMIT_HEADING[..n]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_is_forgotten_only_inside_the_folder() {
        let dir = Path::new("/g");
        let id = "d05d5b63-4b50-4ac3-811b-4b027b8af0c0";
        let [db, wal, _, _, brain, _] = kept(dir, id).unwrap();
        assert_eq!(
            db,
            dir.join("antigravity-cli")
                .join("conversations")
                .join(format!("{id}.db"))
        );
        assert_eq!(brain, dir.join("antigravity-cli").join("brain").join(id));
        assert_eq!(wal.file_name().unwrap(), format!("{id}.db-wal").as_str());
        assert!(kept(dir, "../../../../etc/passwd-0000000000000000000").is_none());
        assert!(kept(dir, "").is_none());
    }

    #[test]
    fn agy_failures_are_told_from_replies() {
        let said = format!(
            "\n{} failed to construct executor: unknown component\n",
            crate::classify::AGY_WARNING
        );
        assert_eq!(
            failure(&said),
            Some("failed to construct executor: unknown component")
        );
        assert_eq!(failure("All done."), None);
    }

    #[test]
    fn only_the_whole_limit_reply_is_the_plans_limit() {
        let said = "Usage Limit Reached\n\nYou have reached your current quota for this period. \
                    Your limit will reset in 5 days, 6 hours.";
        assert_eq!(
            limit(said),
            Some(
                "You have reached your current quota for this period. Your limit will reset in \
                 5 days, 6 hours."
            )
        );
        // The model speaking of quotas, the heading among other words, or a long reply that
        // opens so: the model's own.
        let quoted = "Here is what it says:\nUsage Limit Reached\n\nYou have reached your \
                      current quota for this period.";
        assert_eq!(limit(quoted), None);
        assert_eq!(limit("Usage Limit Reached\n\nMy notes on quotas."), None);
        let long = format!("{said}\n\n{}", "More words. ".repeat(50));
        assert_eq!(limit(&long), None);
        // Held while it may still be one, shown as soon as it cannot.
        assert!(may_fail("\nUsage Li") && may_fail(said));
        assert!(!may_fail("Usage is") && !may_fail("OK"));
    }
}
