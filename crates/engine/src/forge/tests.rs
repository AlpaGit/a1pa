//! The forges' answers read, and a fake CLI run in a repository.

use super::*;

#[test]
fn a_remote_names_its_forge() {
    for (url, kind) in [
        ("https://github.com/o/r.git", Some(ForgeKind::Github)),
        ("git@github.com:o/r.git", Some(ForgeKind::Github)),
        ("https://github.acme.example/o/r", Some(ForgeKind::Github)),
        ("git@acme.ghe.com:o/r.git", Some(ForgeKind::Github)),
        (
            "ssh://git@gitlab.example.com:2222/o/r",
            Some(ForgeKind::Gitlab),
        ),
        ("https://user@codeberg.org/o/r", Some(ForgeKind::Gitea)),
        ("https://forgejo.home.lan/o/r", Some(ForgeKind::Gitea)),
        ("https://bitbucket.org/o/r", None),
        ("/srv/git/r.git", None),
        (r"C:\repos\r.git", None),
    ] {
        assert_eq!(forge_of(url), kind, "{url}");
    }
    assert_eq!(number_of_url("https://github.com/o/r/pull/42"), Some(42));
    assert_eq!(
        number_of_url("https://gitlab.com/o/r/-/merge_requests/7/"),
        Some(7)
    );
}

/// Each CLI's pull request read the same way: its state and its checks, the failed first.
#[test]
fn a_pull_request_reads_with_its_checks_failed_first() {
    let gh = r#"{"isDraft":false,"number":42,"state":"OPEN","title":"Parse empty input","url":"https://github.com/o/r/pull/42",
        "statusCheckRollup":[
          {"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://ci/1"},
          {"__typename":"CheckRun","name":"test","status":"IN_PROGRESS","conclusion":"","detailsUrl":"https://ci/2"},
          {"__typename":"StatusContext","context":"deploy","state":"ERROR","targetUrl":"https://ci/3"},
          {"__typename":"CheckRun","name":"docs","status":"COMPLETED","conclusion":"SKIPPED","detailsUrl":""}]}"#;
    let pr = parse::pr(ForgeKind::Github, gh, "b").unwrap();
    assert_eq!((pr.number, pr.state), (42, PrState::Open));
    let order: Vec<(&str, CheckState)> = pr
        .checks
        .iter()
        .map(|c| (c.name.as_str(), c.state))
        .collect();
    assert_eq!(
        order,
        [
            ("deploy", CheckState::Failed),
            ("test", CheckState::Running),
            ("lint", CheckState::Passed),
            ("docs", CheckState::Skipped)
        ]
    );
    let draft = gh.replace(r#""isDraft":false"#, r#""isDraft":true"#);
    assert_eq!(
        parse::pr(ForgeKind::Github, &draft, "b").unwrap().state,
        PrState::Draft
    );

    let glab = r#"{"iid":7,"title":"Fix","web_url":"https://gitlab.com/o/r/-/merge_requests/7","state":"merged","draft":false,
        "head_pipeline":{"status":"failed","web_url":"https://gitlab.com/p/1"}}"#;
    let mr = parse::pr(ForgeKind::Gitlab, glab, "b").unwrap();
    assert_eq!(
        (mr.number, mr.state, mr.checks[0].state),
        (7, PrState::Merged, CheckState::Failed)
    );

    let tea = r#"[{"index":"3","state":"closed","url":"u3","title":"Old","head":"b","ci":""},
        {"index":"9","state":"open","url":"u9","title":"New","head":"b","ci":"success"},
        {"index":"5","state":"open","url":"u5","title":"Other","head":"c","ci":""}]"#;
    let pr = parse::pr(ForgeKind::Gitea, tea, "b").unwrap();
    assert_eq!((pr.number, pr.checks[0].state), (9, CheckState::Passed));
    assert_eq!(parse::pr(ForgeKind::Gitea, tea, "none"), None);
}

#[test]
fn an_issue_or_a_pull_request_joins_a_message_whole() {
    let gh = r#"{"number":12,"title":"Crash on: empty / input","body":"Steps\n1. run","state":"OPEN","url":"https://github.com/o/r/issues/12"}"#;
    let item = parse::item(ForgeKind::Github, gh, false).unwrap();
    let (name, text) = said::joined(ForgeKind::Github, &item);
    assert_eq!(name, "Issue 12, Crash on  empty   input.md");
    assert!(text.starts_with("Issue #12 on GitHub (open): Crash on: empty / input\nhttps://"));
    assert!(text.contains("Steps\n1. run"), "{text}");
    let glab = r#"{"iid":4,"title":"MR","description":"Body","state":"opened","web_url":"w"}"#;
    let mr = parse::item(ForgeKind::Gitlab, glab, true).unwrap();
    assert_eq!((mr.number, mr.pr, mr.body.as_str()), (4, true, "Body"));
    // GitHub's issues hold its pull requests: one read as an issue is a pull request still (the
    // real trial's `/issue 1` named its pull request an issue).
    let pull = r#"{"number":1,"title":"Say hello","body":"","state":"OPEN","url":"https://github.com/o/r/pull/1"}"#;
    assert!(parse::item(ForgeKind::Github, pull, false).unwrap().pr);
    // A repository named "pull" holds issues all the same.
    let issue = r#"{"number":3,"title":"t","body":"","state":"OPEN","url":"https://github.com/o/pull/issues/3"}"#;
    assert!(!parse::item(ForgeKind::Github, issue, false).unwrap().pr);
}

/// A fake `gh` in a repository whose remote is on GitHub: the branch's pull request is read, a
/// CLI not signed in says so, and one missing names its forge.
#[tokio::test]
async fn a_fake_cli_answers_for_the_branch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q", "-b", "feature"]);
    git(&["remote", "add", "origin", "https://github.com/o/r.git"]);
    let (fake, out) = fake_cli(dir.path());
    std::fs::write(
        &out,
        r#"{"isDraft":false,"number":3,"state":"OPEN","title":"T","url":"https://github.com/o/r/pull/3","statusCheckRollup":[]}"#,
    )
    .unwrap();
    let (kind, branch) = located(&root).await.unwrap();
    assert_eq!((kind, branch.as_str()), (ForgeKind::Github, "feature"));
    let pr = run::status(&fake, kind, &root, &branch)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((pr.number, pr.state), (3, PrState::Open));
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
    assert!(args.contains("pr view --json"), "{args}");
    std::fs::write(
        dir.path().join("fail.txt"),
        "To get started with GitHub CLI, please run:  gh auth login",
    )
    .unwrap();
    let e = run::status(&fake, kind, &root, &branch).await.unwrap_err();
    assert_eq!(e, ForgeError::SignedOut(ForgeKind::Github));
    std::fs::write(
        dir.path().join("fail.txt"),
        "no pull requests found for branch \"feature\"",
    )
    .unwrap();
    assert_eq!(run::status(&fake, kind, &root, &branch).await, Ok(None));
    // A pull request made: its description on the standard input, line breaks kept.
    std::fs::remove_file(dir.path().join("fail.txt")).unwrap();
    let made = run::create(
        &fake,
        kind,
        &root,
        &branch,
        Some("main"),
        "T",
        "first\nsecond",
    )
    .await
    .unwrap();
    assert_eq!(made.number, 3);
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
    assert!(
        args.contains("pr create --title T --body-file - --base main"),
        "{args}"
    );
    let input = std::fs::read_to_string(dir.path().join("stdin.txt")).unwrap();
    assert!(
        input.contains("first") && input.contains("second"),
        "{input}"
    );
    let gone = run::cli(&dir.path().join("nothing-here"), kind, &root, &["pr"]).await;
    assert_eq!(gone, Err(ForgeError::Missing(ForgeKind::Github)));
    // The default branch offers no pull request, and its forge is not asked.
    git(&["checkout", "-q", "-b", "main"]);
    assert_eq!(
        look(&root).await,
        (Some("main".into()), PrLook::Unasked(ForgeKind::Github))
    );
}

/// A fake CLI in `dir`: it notes its arguments in `args.txt`, keeps what `create` gets on its
/// standard input in `stdin.txt`, prints `out.txt`, and fails with `fail.txt` on its error stream
/// when that file is there.
fn fake_cli(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    #[cfg(windows)]
    let (name, script) = (
        "gh.cmd",
        "@echo off\r\necho %*>>\"%~dp0args.txt\"\r\nif \"%2\"==\"create\" findstr \"^\" >\"%~dp0stdin.txt\"\r\nif exist \"%~dp0fail.txt\" (type \"%~dp0fail.txt\" 1>&2 & exit /b 1)\r\ntype \"%~dp0out.txt\"\r\n",
    );
    #[cfg(not(windows))]
    let (name, script) = (
        "gh",
        "#!/bin/sh\nd=$(dirname \"$0\")\necho \"$@\" >> \"$d/args.txt\"\nif [ \"$2\" = create ]; then cat > \"$d/stdin.txt\"; fi\nif [ -f \"$d/fail.txt\" ]; then cat \"$d/fail.txt\" >&2; exit 1; fi\ncat \"$d/out.txt\"\n",
    );
    let fake = dir.join(name);
    std::fs::write(&fake, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    (fake, dir.join("out.txt"))
}

/// A pull request's head as each CLI says it: its branch, a fork or not, open or not; Gitea's,
/// which does not say where it lives, taken for a fork.
#[test]
fn a_pull_requests_head_reads_with_its_fork() {
    let gh = r#"{"headRefName":"fix-x","isCrossRepository":true,"state":"OPEN"}"#;
    assert_eq!(
        parse::head(ForgeKind::Github, gh),
        Some(PrHead {
            branch: "fix-x".into(),
            fork: true,
            open: true
        })
    );
    let glab =
        r#"{"source_branch":"b","source_project_id":4,"target_project_id":4,"state":"merged"}"#;
    let mr = parse::head(ForgeKind::Gitlab, glab).unwrap();
    assert_eq!((mr.fork, mr.open), (false, false));
    let tea = r#"{"head":"c","state":"open"}"#;
    assert!(parse::head(ForgeKind::Gitea, tea).unwrap().fork);
    assert_eq!(
        parse::head(
            ForgeKind::Github,
            r#"{"headRefName":"","isCrossRepository":false}"#
        ),
        None
    );
    assert_eq!(head_ref(ForgeKind::Gitlab, 7), "merge-requests/7/head");
}
