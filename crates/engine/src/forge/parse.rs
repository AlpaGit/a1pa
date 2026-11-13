//! What each forge's CLI answers, read: a remote's forge, a pull request and its checks, an issue
//! or a pull request by its number. Pure: the tests read the answers the CLIs give.

use serde_json::Value;

use super::{Check, CheckState, ForgeKind, Item, Pr, PrState};

/// The forge of remote `url` (`https://host/…`, `git@host:…`, `ssh://git@host/…`), by its host:
/// GitHub, a host that says GitLab, Codeberg or a host that says Gitea or Forgejo; None: another.
pub fn forge_of(url: &str) -> Option<ForgeKind> {
    let url = url.trim();
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        // The SSH shorthand: `user@host:path`.
        None => url.split_once(':')?.0,
    };
    let host = rest.split(['/', ':']).next()?;
    let host = host.rsplit('@').next()?.to_ascii_lowercase();
    // GitHub Enterprise too: a host of the company that says GitHub, or GitHub's own cloud.
    if host.contains("github") || host.ends_with(".ghe.com") {
        Some(ForgeKind::Github)
    } else if host.contains("gitlab") {
        Some(ForgeKind::Gitlab)
    } else if host == "codeberg.org" || host.contains("gitea") || host.contains("forgejo") {
        Some(ForgeKind::Gitea)
    } else {
        None
    }
}

/// The number at the end of a pull request's page (`…/pull/42`, `…/merge_requests/7`).
pub fn number_of_url(url: &str) -> Option<u64> {
    url.trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()?
        .parse()
        .ok()
}

/// The last page address a CLI printed (what `pr create` says when it made one).
pub(super) fn url_in(out: &str) -> Option<&str> {
    out.split_whitespace()
        .rev()
        .find(|w| w.starts_with("https://") || w.starts_with("http://"))
}

/// A number given as one or as text (`tea` says each field as text).
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn text(v: &Value, key: &str) -> String {
    // Owned: the pull request keeps its words.
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The pull request `json` holds, as `kind`'s CLI writes it for the branch checked out
/// (`branch`: `tea` lists them all). None: the branch has none.
pub(super) fn pr(kind: ForgeKind, json: &str, branch: &str) -> Option<Pr> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut pr = match kind {
        ForgeKind::Github => github(&v)?,
        ForgeKind::Gitlab => gitlab(&v)?,
        ForgeKind::Gitea => gitea(&v, branch)?,
    };
    // The checks that need the user first; stable within a state.
    pr.checks.sort_by_key(|c| c.state);
    Some(pr)
}

fn github(v: &Value) -> Option<Pr> {
    let state = match v.get("state")?.as_str()? {
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        _ if v.get("isDraft").and_then(Value::as_bool) == Some(true) => PrState::Draft,
        _ => PrState::Open,
    };
    let checks = v
        .get("statusCheckRollup")
        .and_then(Value::as_array)
        .map(|all| all.iter().filter_map(github_check).collect())
        .unwrap_or_default();
    Some(Pr {
        number: number(v.get("number")?)?,
        title: text(v, "title"),
        url: text(v, "url"),
        state,
        checks,
    })
}

/// A check run (a CI job) or a commit status, as GitHub rolls them up.
fn github_check(c: &Value) -> Option<Check> {
    let field = |k: &str| c.get(k).and_then(Value::as_str);
    let (name, state, url) = match field("__typename") {
        Some("StatusContext") => {
            let state = match field("state")? {
                "SUCCESS" => CheckState::Passed,
                "PENDING" | "EXPECTED" => CheckState::Running,
                _ => CheckState::Failed,
            };
            (field("context")?, state, field("targetUrl"))
        }
        _ => {
            let state = match (field("status"), field("conclusion")) {
                (Some(s), _) if s != "COMPLETED" => CheckState::Running,
                (_, Some("SUCCESS" | "NEUTRAL")) => CheckState::Passed,
                (_, Some("SKIPPED")) => CheckState::Skipped,
                _ => CheckState::Failed,
            };
            (field("name")?, state, field("detailsUrl"))
        }
    };
    Some(Check {
        // Owned: the check keeps its name and page.
        name: name.to_string(),
        state,
        url: url.unwrap_or_default().to_string(),
    })
}

fn gitlab(v: &Value) -> Option<Pr> {
    let draft = v.get("draft").and_then(Value::as_bool) == Some(true)
        || v.get("work_in_progress").and_then(Value::as_bool) == Some(true);
    let state = match v.get("state")?.as_str()? {
        "merged" => PrState::Merged,
        "closed" | "locked" => PrState::Closed,
        _ if draft => PrState::Draft,
        _ => PrState::Open,
    };
    // Its pipeline stands for its checks.
    let checks = v
        .get("head_pipeline")
        .filter(|p| !p.is_null())
        .and_then(|p| {
            Some(Check {
                // Owned: a check keeps its name (one pipeline per merge request).
                name: "pipeline".to_string(),
                state: pipeline(p.get("status")?.as_str()?),
                url: text(p, "web_url"),
            })
        })
        .into_iter()
        .collect();
    Some(Pr {
        number: number(v.get("iid")?)?,
        title: text(v, "title"),
        url: text(v, "web_url"),
        state,
        checks,
    })
}

/// A pipeline's or a CI's status, as GitLab and Gitea say it.
fn pipeline(status: &str) -> CheckState {
    match status {
        "success" => CheckState::Passed,
        "skipped" => CheckState::Skipped,
        "failed" | "failure" | "error" | "canceled" | "cancelled" => CheckState::Failed,
        _ => CheckState::Running,
    }
}

fn gitea(v: &Value, branch: &str) -> Option<Pr> {
    let all = v.as_array()?;
    let mine = |p: &&Value| p.get("head").and_then(Value::as_str) == Some(branch);
    // The open one first, else the latest.
    let p = all
        .iter()
        .filter(mine)
        .find(|p| p.get("state").and_then(Value::as_str) == Some("open"))
        .or_else(|| all.iter().find(mine))?;
    let state = match p.get("state")?.as_str()? {
        "merged" => PrState::Merged,
        "closed" => PrState::Closed,
        _ => PrState::Open,
    };
    let checks = p
        .get("ci")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| Check {
            // Owned: a check keeps its name (one state for the whole of CI).
            name: "ci".to_string(),
            state: pipeline(s.trim()),
            url: String::new(),
        })
        .into_iter()
        .collect();
    Some(Pr {
        number: number(p.get("index")?)?,
        title: text(p, "title"),
        url: text(p, "url"),
        state,
        checks,
    })
}

/// The issue or pull request `json` holds, as `kind`'s CLI writes it (`pr`: it was read as a
/// pull request).
pub(super) fn item(kind: ForgeKind, json: &str, pr: bool) -> Option<Item> {
    let v: Value = serde_json::from_str(json).ok()?;
    let (n, body, url) = match kind {
        ForgeKind::Github => ("number", "body", "url"),
        ForgeKind::Gitlab => ("iid", "description", "web_url"),
        ForgeKind::Gitea => ("index", "body", "url"),
    };
    let url = text(&v, url);
    Some(Item {
        number: number(v.get(n)?)?,
        // A pull request read as an issue (GitHub's issues hold its pull requests too, under
        // the same numbers): its page says it is one, by the part just before its number.
        pr: pr
            || matches!(
                url.trim_end_matches('/').rsplit('/').nth(1),
                Some("pull" | "pulls" | "merge_requests")
            ),
        title: text(&v, "title"),
        state: text(&v, "state").to_lowercase(),
        url,
        body: text(&v, body),
    })
}

/// A pull request's head as its CLI says it: its branch, whether it comes from another
/// repository (a fork: its code is a stranger's), and whether it is still open.
pub(super) fn head(kind: ForgeKind, json: &str) -> Option<super::PrHead> {
    let v: Value = serde_json::from_str(json).ok()?;
    let (branch, fork, open) = match kind {
        ForgeKind::Github => (
            text(&v, "headRefName"),
            v.get("isCrossRepository").and_then(Value::as_bool)?,
            text(&v, "state").eq_ignore_ascii_case("open"),
        ),
        ForgeKind::Gitlab => (
            text(&v, "source_branch"),
            // Either id missing: taken for a fork, so that nothing runs unasked.
            match (v.get("source_project_id"), v.get("target_project_id")) {
                (Some(a), Some(b)) => a != b,
                _ => true,
            },
            text(&v, "state") == "opened",
        ),
        // Its JSON says nothing of where the head lives: taken for a fork, so that nothing of
        // its code runs before the user says so.
        ForgeKind::Gitea => (text(&v, "head"), true, text(&v, "state") == "open"),
    };
    // A fork is fetched by the ref its forge publishes: its branch's name is not needed.
    (fork || !branch.is_empty()).then_some(super::PrHead { branch, fork, open })
}
