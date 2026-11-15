//! Reading git's machine output: `status --porcelain=v2 --branch -z`, `diff --numstat -z` and
//! `for-each-ref`. Every format here is documented as stable for scripts.

use std::collections::HashMap;

use crate::{Branch, Change, ChangeKind, Head};

/// What `status --porcelain=v2 --branch -z` tells.
#[derive(Debug, Default, PartialEq)]
pub struct Porcelain {
    pub head: Option<Head>,
    /// The commit HEAD is on, whole (None: a branch with no commit yet).
    pub oid: Option<Box<str>>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub changes: Vec<Change>,
}

pub fn status(out: &str) -> Porcelain {
    let mut p = Porcelain::default();
    let mut oid = String::new();
    let mut head: Option<String> = None;
    let mut fields = out.split('\0').filter(|f| !f.is_empty());
    while let Some(entry) = fields.next() {
        if let Some(header) = entry.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.oid" => oid = value.to_string(),
                "branch.head" => head = Some(value.to_string()),
                "branch.upstream" => p.upstream = Some(value.to_string()),
                "branch.ab" => {
                    for part in value.split(' ') {
                        if let Some(n) = part.strip_prefix('+') {
                            p.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            p.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = entry.as_bytes().first().copied();
        let change = match kind {
            // Ordinary: "1 XY sub mH mI mW hH hI path".
            Some(b'1') => entry
                .splitn(9, ' ')
                .nth(8)
                .map(|path| (path.to_string(), xy_kind(entry), staged(entry), None)),
            // Renamed or copied: "2 XY sub mH mI mW hH hI Xscore path", then the old path
            // (kept: the diff pairs both, and says the old name).
            Some(b'2') => {
                let path = entry.splitn(10, ' ').nth(9).map(str::to_string);
                let from = fields.next().map(str::to_string);
                path.map(|p| (p, ChangeKind::Renamed, staged(entry), from))
            }
            // Unmerged: "u XY sub m1 m2 m3 mW h1 h2 h3 path".
            Some(b'u') => entry
                .splitn(11, ' ')
                .nth(10)
                .map(|path| (path.to_string(), ChangeKind::Conflicted, false, None)),
            Some(b'?') => entry
                .get(2..)
                .map(|path| (path.to_string(), ChangeKind::Untracked, false, None)),
            _ => None,
        };
        if let Some((path, kind, staged, from)) = change {
            p.changes.push(Change {
                path,
                kind,
                staged,
                added: None,
                removed: None,
                from,
            });
        }
    }
    p.head = head.map(|h| match h.as_str() {
        "(detached)" => Head::Detached(oid.chars().take(7).collect()),
        _ if oid == "(initial)" => Head::Unborn(h),
        _ => Head::Branch(h),
    });
    p.oid = (!oid.is_empty() && oid != "(initial)").then(|| oid.into_boxed_str());
    // Files in conflict first, in git's order otherwise: what an operation waits on is what a
    // short list keeps in sight.
    p.changes
        .sort_by_key(|c| c.kind != crate::ChangeKind::Conflicted);
    p
}

/// Whether the index holds a change (its first letter, X, is not ".").
fn staged(entry: &str) -> bool {
    entry.get(2..3).is_some_and(|x| x != ".")
}

/// The kind of an ordinary change, from its index and worktree letters.
fn xy_kind(entry: &str) -> ChangeKind {
    let xy = entry.get(2..4).unwrap_or("..");
    if xy.contains('D') {
        ChangeKind::Deleted
    } else if xy.contains('A') {
        ChangeKind::Added
    } else if xy.contains('T') {
        ChangeKind::TypeChanged
    } else {
        ChangeKind::Modified
    }
}

/// Lines added and removed by path, from `diff --numstat -z` (binary files have none).
pub fn numstat(out: &str) -> HashMap<String, (u32, u32)> {
    let mut counts = HashMap::new();
    let mut fields = out.split('\0');
    while let Some(entry) = fields.next() {
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        // A rename: the path is empty and the old and new paths follow.
        let path = if path.is_empty() {
            fields.next();
            fields.next().unwrap_or("").to_string()
        } else {
            path.to_string()
        };
        if let (Ok(a), Ok(r)) = (added.parse::<u32>(), removed.parse::<u32>()) {
            let e = counts.entry(path).or_insert((0, 0));
            e.0 += a;
            e.1 += r;
        }
    }
    counts
}

/// Branches from `for-each-ref --format=%(HEAD)%00%(refname) refs/heads refs/remotes`: local
/// ones, then the remote ones that have no local branch yet (switching to one creates it).
/// `remotes` are the configured remote names: one may hold a "/", so they are matched whole.
pub fn branches(out: &str, remotes: &[String]) -> Vec<Branch> {
    let mut names: Vec<&String> = remotes.iter().collect();
    names.sort_by_key(|r| std::cmp::Reverse(r.len()));
    let mut local: Vec<Branch> = Vec::new();
    let mut remote: Vec<(String, String)> = Vec::new();
    for line in out.lines() {
        let Some((head, refname)) = line.split_once('\0') else {
            continue;
        };
        if let Some(name) = refname.strip_prefix("refs/heads/") {
            local.push(Branch {
                name: name.to_string(),
                remote: None,
                current: head == "*",
            });
        } else if let Some(rest) = refname.strip_prefix("refs/remotes/") {
            let split = names
                .iter()
                .find_map(|r| {
                    rest.strip_prefix(r.as_str())
                        .and_then(|n| n.strip_prefix('/'))
                        .map(|n| (r.to_string(), n))
                })
                .or_else(|| rest.split_once('/').map(|(r, n)| (r.to_string(), n)));
            if let Some((r, name)) = split
                && name != "HEAD"
            {
                remote.push((r, name.to_string()));
            }
        }
    }
    let mut out = local.clone();
    for (r, name) in remote {
        if !out.iter().any(|b| b.name == name) {
            out.push(Branch {
                name,
                remote: Some(r),
                current: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_on_a_branch() {
        let out = "# branch.oid 1234567890abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\0\
1 .M N... 100644 100644 100644 aaa bbb src/a file.rs\0\
1 A. N... 000000 100644 100644 000 ccc new.rs\0\
1 D. N... 100644 000000 000000 ddd 000 gone.rs\0\
2 R. N... 100644 100644 100644 eee eee R100 moved.rs\0old.rs\0\
u UU N... 100644 100644 100644 100644 f1 f2 f3 both.rs\0\
? notes.txt\0";
        let p = status(out);
        assert_eq!(p.head, Some(Head::Branch("main".into())));
        assert_eq!(p.upstream.as_deref(), Some("origin/main"));
        assert_eq!((p.ahead, p.behind), (2, 3));
        let kinds: Vec<(&str, ChangeKind)> = p
            .changes
            .iter()
            .map(|c| (c.path.as_str(), c.kind))
            .collect();
        assert_eq!(
            kinds,
            // Files in conflict first, git's order otherwise.
            vec![
                ("both.rs", ChangeKind::Conflicted),
                ("src/a file.rs", ChangeKind::Modified),
                ("new.rs", ChangeKind::Added),
                ("gone.rs", ChangeKind::Deleted),
                ("moved.rs", ChangeKind::Renamed),
                ("notes.txt", ChangeKind::Untracked),
            ]
        );
        // A rename keeps its old name; nothing else has one.
        let from: Vec<Option<&str>> = p.changes.iter().map(|c| c.from.as_deref()).collect();
        assert_eq!(from, [None, None, None, None, Some("old.rs"), None]);
    }

    #[test]
    fn detached_and_unborn_heads() {
        assert_eq!(
            status("# branch.oid abcdef1234\0# branch.head (detached)\0").head,
            Some(Head::Detached("abcdef1".into()))
        );
        assert_eq!(
            status("# branch.oid (initial)\0# branch.head main\0").head,
            Some(Head::Unborn("main".into()))
        );
    }

    #[test]
    fn numstat_counts_and_renames() {
        let out = "3\t1\tsrc/a.rs\0-\t-\timage.png\0".to_string() + "5\t0\t\0old.rs\0moved.rs\0";
        let c = numstat(&out);
        assert_eq!(c.get("src/a.rs"), Some(&(3, 1)));
        assert_eq!(c.get("moved.rs"), Some(&(5, 0)));
        assert_eq!(c.get("image.png"), None);
    }

    #[test]
    fn local_then_remote_only_branches() {
        let out = "*\0refs/heads/main\n \0refs/heads/dev\n \0refs/remotes/origin/HEAD\n \0refs/remotes/origin/main\n \0refs/remotes/origin/feature/x\n";
        let b = branches(out, &["origin".to_string()]);
        assert_eq!(
            b,
            vec![
                Branch {
                    name: "main".into(),
                    remote: None,
                    current: true
                },
                Branch {
                    name: "dev".into(),
                    remote: None,
                    current: false
                },
                Branch {
                    name: "feature/x".into(),
                    remote: Some("origin".into()),
                    current: false
                },
            ]
        );
    }

    #[test]
    fn remote_names_with_a_slash() {
        let out = " \0refs/remotes/team/a/feature/x\n \0refs/remotes/origin/main\n";
        let b = branches(out, &["origin".to_string(), "team/a".to_string()]);
        assert_eq!(
            b[0],
            Branch {
                name: "feature/x".into(),
                remote: Some("team/a".into()),
                current: false
            }
        );
        assert_eq!(
            b[1],
            Branch {
                name: "main".into(),
                remote: Some("origin".into()),
                current: false
            }
        );
    }

    #[test]
    fn staged_changes() {
        let out = concat!(
            "1 M. N... 100644 100644 100644 a b staged.rs\0",
            "1 .M N... 100644 100644 100644 a b loose.rs\0"
        );
        let p = status(out);
        assert!(p.changes[0].staged);
        assert!(!p.changes[1].staged);
    }
}
