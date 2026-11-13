//! Running a forge's CLI: in the repository, with the user's environment (the login shell's on
//! macOS and Linux), told it may not ask anything, no window, bounded in time.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use super::{ForgeError, ForgeKind, Item, Pr, parse};

/// A forge answers over the network: room for a slow one, never forever.
const LIMIT: Duration = Duration::from_secs(60);

/// What keeps each CLI from asking or decorating: no prompt, no color, no pager, no update notice.
const QUIET: &[(&str, &str)] = &[
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("GLAB_NO_PROMPT", "1"),
    ("NO_PROMPT", "1"),
    ("NO_COLOR", "1"),
    ("PAGER", "cat"),
    ("GH_PAGER", "cat"),
    ("GIT_TERMINAL_PROMPT", "0"),
];

/// The forge's CLI on this machine; None: not installed.
pub(super) fn program(kind: ForgeKind) -> Option<PathBuf> {
    alpaa_connectors::find_program(kind.program())
}

/// Runs `program args…` in `root`: its standard output, or what went wrong in its own words.
pub(super) async fn cli(
    program: &Path,
    kind: ForgeKind,
    root: &Path,
    args: &[&str],
) -> Result<String, ForgeError> {
    cli_fed(program, kind, root, args, None).await
}

/// `cli`, with `input` on the CLI's standard input: a long text that a command line could not
/// carry (Windows bounds it, and a script wrapper refuses a line break in its arguments).
async fn cli_fed(
    program: &Path,
    kind: ForgeKind,
    root: &Path,
    args: &[&str],
    input: Option<&str>,
) -> Result<String, ForgeError> {
    let mut cmd = tokio::process::Command::new(program);
    // The login shell's variables over a1pa's own, the PATH among them (the CLI finds git).
    cmd.envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        .envs(QUIET.iter().copied())
        .args(args)
        .current_dir(root)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // No console window flashes for each call.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ForgeError::Missing(kind),
        _ => ForgeError::Failed(e.to_string()),
    })?;
    let feed = child.stdin.take();
    let run = async move {
        if let (Some(mut pipe), Some(input)) = (feed, input) {
            use tokio::io::AsyncWriteExt;
            // A CLI that leaves early closes its end: what it said tells why, not the pipe.
            let _ = pipe.write_all(input.as_bytes()).await;
        }
        child.wait_with_output().await
    };
    let out = tokio::time::timeout(LIMIT, run)
        .await
        .map_err(|_| ForgeError::TooLong)?
        // Owned: the error says itself past the process.
        .map_err(|e| ForgeError::Failed(e.to_string()))?;
    if out.status.success() {
        // Owned: the answer outlives the process's buffers (one per call).
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    // Owned: the words that say what failed, read again by `classify` (a few lines).
    let err = match err.trim() {
        "" => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        e => e.to_string(),
    };
    Err(classify(kind, err))
}

/// What a failure means: a CLI not signed in, or its own words.
fn classify(kind: ForgeKind, err: String) -> ForgeError {
    let low = err.to_lowercase();
    let signed_out = [
        "auth login",
        "not logged in",
        "no token",
        "authentication",
        "http 401",
        "401 unauthorized",
        "no gitea login",
        "login add",
    ]
    .iter()
    .any(|w| low.contains(w));
    if signed_out {
        ForgeError::SignedOut(kind)
    } else {
        ForgeError::Failed(last_lines(&err))
    }
}

/// The last lines of a CLI's words, where it says what failed (400 characters at most).
fn last_lines(err: &str) -> String {
    // Collected: the last three are taken from the end; joined, they are the words kept.
    let lines: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(3)..].join("\n");
    match tail.char_indices().nth(400) {
        Some((cut, _)) => tail[..cut].to_string(),
        None => tail,
    }
}

/// Whether a failure says there is no such pull request or issue (as each CLI words it).
fn none_found(err: &ForgeError) -> bool {
    let ForgeError::Failed(why) = err else {
        return false;
    };
    let low = why.to_lowercase();
    [
        "no pull requests found",
        "no open merge request",
        "could not resolve to a pullrequest",
        "could not resolve to an issue",
        "404 not found",
        "http 404",
    ]
    .iter()
    .any(|w| low.contains(w))
}

/// The pull request of `branch`; None: it has none.
pub(super) async fn status(
    program: &Path,
    kind: ForgeKind,
    root: &Path,
    branch: &str,
) -> Result<Option<Pr>, ForgeError> {
    let args: &[&str] = match kind {
        ForgeKind::Github => &[
            "pr",
            "view",
            "--json",
            "number,title,url,state,isDraft,statusCheckRollup",
        ],
        ForgeKind::Gitlab => &["mr", "view", "-F", "json"],
        ForgeKind::Gitea => &[
            "pr",
            "list",
            "--state",
            "all",
            "--limit",
            "100",
            "--fields",
            "index,state,url,title,head,ci",
            "-o",
            "json",
        ],
    };
    match cli(program, kind, root, args).await {
        // A list (Gitea) may hold no pull request of the branch; a pull request's own page
        // (GitHub, GitLab) that does not read is not "none".
        Ok(out) => match (parse::pr(kind, &out, branch), kind) {
            (None, ForgeKind::Github | ForgeKind::Gitlab) => Err(ForgeError::Unreadable),
            (pr, _) => Ok(pr),
        },
        Err(e) if none_found(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Creates the pull request of `branch` toward `base` (None: the forge's default branch).
pub(super) async fn create(
    program: &Path,
    kind: ForgeKind,
    root: &Path,
    branch: &str,
    base: Option<&str>,
    title: &str,
    body: &str,
) -> Result<Pr, ForgeError> {
    // Allocated: the arguments, once per creation.
    let mut args: Vec<&str> = match kind {
        // The description on the standard input (`-`): any length, any line breaks. No `--head`:
        // gh finds where the branch is pushed (a fork's owner, an upstream of another name).
        ForgeKind::Github => vec!["pr", "create", "--title", title, "--body-file", "-"],
        ForgeKind::Gitlab => vec![
            "mr",
            "create",
            "--title",
            title,
            "--description",
            body,
            "--source-branch",
            branch,
            "--yes",
        ],
        ForgeKind::Gitea => vec![
            "pr",
            "create",
            "--title",
            title,
            "--description",
            body,
            "--head",
            branch,
        ],
    };
    if let Some(base) = base {
        let flag = match kind {
            ForgeKind::Gitlab => "--target-branch",
            ForgeKind::Github | ForgeKind::Gitea => "--base",
        };
        args.extend([flag, base]);
    }
    let input = (kind == ForgeKind::Github).then_some(body);
    let out = cli_fed(program, kind, root, &args, input).await?;
    // What it made, read again (its checks start with it); its page if the read fails, and
    // nothing invented when the CLI printed no page.
    match status(program, kind, root, branch).await {
        Ok(Some(pr)) => Ok(pr),
        _ => {
            let url = parse::url_in(&out).ok_or(ForgeError::Unreadable)?;
            Ok(Pr {
                number: parse::number_of_url(url).ok_or(ForgeError::Unreadable)?,
                // Owned: the pull request keeps what it was made with.
                title: title.to_string(),
                url: url.to_string(),
                state: super::PrState::Open,
                checks: Vec::new(),
            })
        }
    }
}

/// Issue `number`, else the pull request of that number.
pub(super) async fn item(
    program: &Path,
    kind: ForgeKind,
    root: &Path,
    number: u64,
) -> Result<Item, ForgeError> {
    // Allocated: the number as an argument, once.
    let n = number.to_string();
    // Vectors: each forge's two command lines differ in length (once per item read).
    let (issue, pr): (Vec<&str>, Vec<&str>) = match kind {
        ForgeKind::Github => (
            vec!["issue", "view", &n, "--json", "number,title,body,state,url"],
            vec!["pr", "view", &n, "--json", "number,title,body,state,url"],
        ),
        ForgeKind::Gitlab => (
            vec!["issue", "view", &n, "-F", "json"],
            vec!["mr", "view", &n, "-F", "json"],
        ),
        ForgeKind::Gitea => (
            vec!["issue", &n, "-o", "json"],
            vec!["pr", &n, "-o", "json"],
        ),
    };
    let read =
        |out: String, is_pr: bool| parse::item(kind, &out, is_pr).ok_or(ForgeError::Unreadable);
    match cli(program, kind, root, &issue).await {
        Ok(out) => read(out, false),
        Err(e) if none_found(&e) => match cli(program, kind, root, &pr).await {
            Ok(out) => read(out, true),
            Err(e) if none_found(&e) => Err(ForgeError::NotFound(number)),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// Pull request `number`'s head: its branch, whether it comes from a fork, whether it is open.
pub(super) async fn head(
    program: &Path,
    kind: ForgeKind,
    root: &Path,
    number: u64,
) -> Result<super::PrHead, ForgeError> {
    // Allocated: the number as an argument, once.
    let n = number.to_string();
    // Allocated: the few arguments, once per read.
    let args: Vec<&str> = match kind {
        ForgeKind::Github => vec![
            "pr",
            "view",
            &n,
            "--json",
            "headRefName,isCrossRepository,state",
        ],
        ForgeKind::Gitlab => vec!["mr", "view", &n, "-F", "json"],
        ForgeKind::Gitea => vec!["pr", &n, "-o", "json"],
    };
    match cli(program, kind, root, &args).await {
        Ok(out) => parse::head(kind, &out).ok_or(ForgeError::Unreadable),
        Err(e) if none_found(&e) => Err(ForgeError::NotFound(number)),
        Err(e) => Err(e),
    }
}
