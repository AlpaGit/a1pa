//! The forge a repository's remote lives on (GitHub, GitLab, Gitea and Forgejo), reached through
//! its own CLI the user installed (`gh`, `glab`, `tea`), with their credentials, as their pull and
//! push are: the pull request of the branch and its checks, one created, an issue or a pull
//! request read by its number. Nothing without the CLI: the git panel says how to install it.
//! Nothing here waits on a prompt (each CLI is told it may not ask), nor shows a window.

mod engine;
mod parse;
mod run;
pub mod said;
pub mod write;

use std::path::Path;

use serde::{Deserialize, Serialize};

pub use parse::{forge_of, number_of_url};

#[cfg(test)]
mod tests;

/// Which forge, by the CLI that reaches it. Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForgeKind {
    Github,
    Gitlab,
    /// Gitea, Forgejo and Codeberg, which `tea` reaches.
    Gitea,
}

impl ForgeKind {
    /// The CLI that reaches it.
    pub fn program(self) -> &'static str {
        match self {
            ForgeKind::Github => "gh",
            ForgeKind::Gitlab => "glab",
            ForgeKind::Gitea => "tea",
        }
    }

    /// Its name, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            ForgeKind::Github => "GitHub",
            ForgeKind::Gitlab => "GitLab",
            ForgeKind::Gitea => "Gitea",
        }
    }

    /// What signs its CLI in, as its documentation says it.
    pub fn sign_in(self) -> &'static str {
        match self {
            ForgeKind::Github => "gh auth login",
            ForgeKind::Gitlab => "glab auth login",
            ForgeKind::Gitea => "tea login add",
        }
    }

    /// The command its documentation gives to install its CLI on this system; None where it
    /// gives none that one line runs.
    pub fn install(self) -> Option<&'static str> {
        Some(match (self, std::env::consts::OS) {
            (ForgeKind::Github, "windows") => "winget install --id GitHub.cli",
            (ForgeKind::Github, "macos") => "brew install gh",
            (ForgeKind::Gitlab, "windows") => "winget install glab.glab",
            (ForgeKind::Gitlab, "macos") => "brew install glab",
            (ForgeKind::Gitea, "macos") => "brew install tea",
            _ => return None,
        })
    }
}

/// Where a pull request stands. Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

/// Where a check of a pull request stands, the one that needs the user first. Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CheckState {
    Failed,
    Running,
    Passed,
    Skipped,
}

/// A check of a pull request (a CI job, a status): its name, where it stands, its page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub url: String,
}

/// A pull request (a merge request on GitLab): its number, title, page, state and checks, the
/// failed ones first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pr {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: PrState,
    pub checks: Vec<Check>,
}

impl Pr {
    /// How many checks stand at `state`.
    pub fn count(&self, state: CheckState) -> usize {
        self.checks.iter().filter(|c| c.state == state).count()
    }
}

/// What the forge says of a branch's pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrLook {
    /// The remote is on no forge a1pa knows (or there is no remote, or no branch).
    NoForge,
    /// Nothing to ask the forge for this branch, and no pull request to offer: the remote's
    /// default branch, a branch the remote does not follow yet, or one with no commit beyond the
    /// default branch.
    Unasked(ForgeKind),
    /// The branch has no pull request.
    None(ForgeKind),
    Pr(ForgeKind, Pr),
    /// The forge could not be asked: its CLI missing or signed out, or failing.
    Error(ForgeKind, ForgeError),
}

/// An issue or a pull request read by its number, to join a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub number: u64,
    /// A pull request (else an issue).
    pub pr: bool,
    pub title: String,
    pub state: String,
    pub url: String,
    pub body: String,
}

/// A pull request's head, to make a working copy of it (`copies`): its branch, whether it comes
/// from a fork, whether it is still open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrHead {
    pub branch: String,
    pub fork: bool,
    pub open: bool,
}

/// Why an action of the forge did not go through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForgeError {
    NoForge,
    /// Its CLI is not installed.
    Missing(ForgeKind),
    /// Its CLI is not signed in.
    SignedOut(ForgeKind),
    /// No issue or pull request has that number.
    NotFound(u64),
    /// Its CLI took too long to answer.
    TooLong,
    /// Its CLI answered in a form a1pa does not read.
    Unreadable,
    /// The pull request's text has no title (its first line).
    NoTitle,
    /// In the CLI's own words.
    Failed(String),
}

/// The forge of `root`'s remote (the branch's, else `origin`), and the branch checked out (empty
/// on a detached HEAD).
async fn located(root: &Path) -> Result<(ForgeKind, String), ForgeError> {
    let (url, branch) = alpaa_git::remote_of(root)
        .await
        .ok_or(ForgeError::NoForge)?;
    let kind = forge_of(&url).ok_or(ForgeError::NoForge)?;
    Ok((kind, branch))
}

/// The pull request of the branch checked out in `root`, and its checks; with the branch it is
/// about (None: none checked out).
pub async fn look(root: &Path) -> (Option<String>, PrLook) {
    let (kind, branch) = match located(root).await {
        Ok((kind, branch)) if !branch.is_empty() => (kind, branch),
        _ => return (None, PrLook::NoForge),
    };
    let look = if unasked(root, &branch).await {
        PrLook::Unasked(kind)
    } else {
        match run::program(kind) {
            None => PrLook::Error(kind, ForgeError::Missing(kind)),
            Some(program) => match run::status(&program, kind, root, &branch).await {
                Ok(Some(pr)) => PrLook::Pr(kind, pr),
                Ok(None) => PrLook::None(kind),
                Err(e) => PrLook::Error(kind, e),
            },
        }
    };
    (Some(branch), look)
}

/// Whether `branch` has nothing to ask its forge: the remote's default branch as last fetched
/// (not known, `main` and `master` are taken for it), a branch the remote does not follow, or
/// one with no commit beyond the default branch. All read locally, no network.
async fn unasked(root: &Path, branch: &str) -> bool {
    let base = alpaa_git::default_branch(root).await;
    let on_base = match &base {
        Some(base) => base == branch,
        None => matches!(branch, "main" | "master"),
    };
    on_base
        || !alpaa_git::follows_remote(root, branch).await
        || matches!(alpaa_git::ahead_of_default(root).await, Some(0))
}

/// Creates the pull request of the branch checked out in `root`, toward the remote's default
/// branch: `title`, and `body` under it. The forge, the branch and the pull request made.
pub async fn create(
    root: &Path,
    title: &str,
    body: &str,
) -> Result<(ForgeKind, String, Pr), ForgeError> {
    let (kind, branch) = located(root).await?;
    if branch.is_empty() {
        return Err(ForgeError::NoForge);
    }
    let program = run::program(kind).ok_or(ForgeError::Missing(kind))?;
    let base = alpaa_git::default_branch(root).await;
    let pr = run::create(&program, kind, root, &branch, base.as_deref(), title, body).await?;
    Ok((kind, branch, pr))
}

/// Issue or pull request `number` of `root`'s forge, with the forge it comes from.
pub async fn item(root: &Path, number: u64) -> Result<(ForgeKind, Item), ForgeError> {
    let (kind, _) = located(root).await?;
    let program = run::program(kind).ok_or(ForgeError::Missing(kind))?;
    let item = run::item(&program, kind, root, number).await?;
    Ok((kind, item))
}

/// Pull request `number` of `root`'s forge: its forge, and its head.
pub async fn head(root: &Path, number: u64) -> Result<(ForgeKind, PrHead), ForgeError> {
    let (kind, _) = located(root).await?;
    let program = run::program(kind).ok_or(ForgeError::Missing(kind))?;
    let head = run::head(&program, kind, root, number).await?;
    Ok((kind, head))
}

/// The remote's ref that holds pull request `number`'s head, as each forge publishes it.
pub fn head_ref(kind: ForgeKind, number: u64) -> String {
    // Allocated: the ref's name, once per copy.
    match kind {
        ForgeKind::Gitlab => format!("merge-requests/{number}/head"),
        ForgeKind::Github | ForgeKind::Gitea => format!("pull/{number}/head"),
    }
}
