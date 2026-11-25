//! Copy integration through the public engine: conflicts are resolved in the main repository,
//! its branch is pushed, and Undo from the copy's panel targets that same repository.

use super::*;

#[path = "integrate_fixture.rs"]
mod fixture;

/// Another commit arrives in the copy while the model resolves its already requested merge.
struct WritingCopy(parking_lot::Mutex<Option<std::path::PathBuf>>);

impl Provider for WritingCopy {
    fn caps(&self, model: &str) -> Caps {
        Agent.caps(model)
    }

    fn modes(&self, model: &str) -> &'static [Mode] {
        Agent.modes(model)
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        if ask
            .blocks
            .last()
            .is_some_and(|block| block.text.contains("File: "))
            && let Some(copy) = self.0.lock().take()
        {
            std::fs::write(copy.join("later.txt"), "new work after requested merge").unwrap();
            git(&copy, &["add", "later.txt"]).unwrap();
            git(&copy, &["commit", "--quiet", "-m", "later copy work"]).unwrap();
        }
        Agent.call(ask, events, inbox, stop)
    }
}

/// Waits for the public action's outcome, ignoring looks and sync events that precede it.
fn action_ended(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    expected: &Op,
) {
    rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(event)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Git {
                update: GitUpdate::Done { op, result, .. },
                ..
            } = event
                && op == *expected
            {
                result.expect("git action succeeds");
                return;
            }
        }
        panic!("the requested git action ends");
    });
}

/// A restart's on-disk state after git stopped on this exact requested copy revision.
fn interrupted_copy(
    rt: &tokio::runtime::Runtime,
    e: &Engine,
    copy: &crate::copies::WorkCopy,
    by: &str,
) {
    let head = git(&copy.path, &["rev-parse", "HEAD"])
        .unwrap()
        .trim()
        .to_owned();
    let kept = alpaa_git::kept_ref(alpaa_git::stamp_now());
    git(&copy.repo, &["update-ref", &kept, "HEAD"]).unwrap();
    assert!(git(&copy.repo, &["merge", "--no-edit", &head]).is_none());
    let record = rt
        .block_on(alpaa_git::record(&copy.repo))
        .unwrap()
        .expect("conflict record");
    let note = e.inner.sync_note(&copy.repo);
    super::super::note::start_copy(
        &note,
        &kept,
        &super::super::note::CopyRequest {
            copy: copy.clone(),
            head,
            by: Some(by.to_owned()),
        },
    )
    .unwrap();
    super::super::note::note_under_way(&note, &kept, Some(&record), false);
}

/// Each contract gets an independent repository so git's sequential phases do not serialize
/// unrelated scenarios. The cached copy fixture also avoids serializing worktree creation.
fn in_copy(
    base: fixture::Base,
    test: impl FnOnce(
        &tokio::runtime::Runtime,
        &Engine,
        &mut UnboundedReceiver<EngineEvent>,
        &Path,
        &str,
        &crate::copies::WorkCopy,
    ),
) {
    let _heavy = tempfile::heavy();
    crate::tests_without_disk_flush();
    let rt = rt();
    let (data, repos) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let Some((work, id, copy)) = fixture::copy_in(data.path(), repos.path(), base) else {
        return;
    };
    let (e, mut rx) = engine(&rt, data.path());
    e.tests_without_search_index();
    e.set_project(
        &copy.repo,
        crate::projects::ProjectState {
            sync_off: true,
            ..Default::default()
        },
    );
    test(&rt, &e, &mut rx, &work, &id, &copy);
    settled(&rt, &e, &id);
}

fn completed_copy(ff: bool, amend: bool) {
    in_copy(fixture::Base::Local, |rt, e, rx, work, id, copy| {
        let head = git(&copy.path, &["rev-parse", "HEAD"])
            .unwrap()
            .trim()
            .to_owned();
        // Fixture configuration is a file, without another git process per scenario.
        let mut config = std::fs::OpenOptions::new()
            .append(true)
            .open(work.join(".git/config"))
            .unwrap();
        std::io::Write::write_all(
            &mut config,
            if ff {
                b"\n[merge]\n\tff = true\n"
            } else {
                b"\n[merge]\n\tff = false\n"
            },
        )
        .unwrap();
        let before = git(work, &["rev-parse", "HEAD"]);
        let stamp = alpaa_git::stamp_now();
        let kept = alpaa_git::kept_ref(stamp);
        super::super::note::start_copy(
            &e.inner.sync_note(&copy.repo),
            &kept,
            &super::super::note::CopyRequest {
                copy: copy.clone(),
                head: head.clone(),
                by: Some(id.to_owned()),
            },
        )
        .unwrap();
        let mut done = alpaa_git::Synced::default();
        rt.block_on(alpaa_git::worktree::integrate_synced(
            &head,
            work,
            copy.target_branch().unwrap(),
            stamp,
            &mut done,
            &|_| {},
        ))
        .expect("git finishes before the engine can checkpoint its completion");
        if amend {
            std::fs::write(work.join("a.txt"), "user amended the merge\n").unwrap();
            git(work, &["commit", "--quiet", "--amend", "--no-edit", "-a"]).unwrap();
        }
        let completed = git(work, &["rev-parse", "HEAD"]);
        e.git(copy.path.clone(), None);
        let (recovered, line) = ended(rt, rx);
        let (ids, _) = line.expect("the copy's conversation hears its recovered outcome");
        assert!(
            ids.iter().any(|heard| heard == id),
            "all interfaces of the copy receive its recovery"
        );
        if amend {
            assert!(
                recovered.undo.is_none(),
                "a user's amended merge has no invented Undo"
            );
            assert_eq!(git(work, &["rev-parse", "HEAD"]), completed);
            assert_eq!(
                std::fs::read_to_string(work.join("a.txt")).unwrap(),
                "user amended the merge\n"
            );
        } else {
            let undo = recovered
                .undo
                .clone()
                .expect("the original merge keeps Undo");
            e.git_from(
                work.to_path_buf(),
                undo.clone(),
                Some(id.to_owned()),
                copy.path.clone(),
            );
            action_ended(rt, rx, &undo);
            assert_eq!(git(work, &["rev-parse", "HEAD"]), before);
        }
    });
}

#[test]
fn a_completed_copy_fast_forward_recovers_its_original_undo() {
    completed_copy(true, false);
}

#[test]
fn a_completed_copy_merge_never_adopts_a_users_amend() {
    completed_copy(false, true);
}

/// What only a copy's integration does with conflicts: they are resolved in the main repository
/// (the outcome names it), the requested revision alone goes in though the copy gains a commit
/// while the model resolves, the copy stays for that work, and Undo from the copy's panel puts the
/// main repository back. The resolution itself, then its push, is a commit's sync
/// (`a_commit_is_synced_its_conflicts_settled_and_pushed`), and a copy's push is
/// `a_copys_success_survives_a_remote_rebase_that_rewrites_its_commit`: the sync is off here,
/// nothing goes to the remote.
#[test]
fn a_copys_conflicts_are_resolved_in_its_repository_and_undone_from_its_panel() {
    let _heavy = tempfile::heavy();
    crate::tests_without_disk_flush();
    let rt = rt();
    let (data, repos) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let Some((work, id, copy)) = fixture::copy_in(data.path(), repos.path(), fixture::Base::Remote)
    else {
        return;
    };
    let writer = Arc::new(WritingCopy(parking_lot::Mutex::new(None)));
    let (e, mut rx) = engine_with(&rt, data.path(), Arc::clone(&writer) as Arc<dyn Provider>);
    e.tests_without_search_index();
    e.set_project(
        &copy.repo,
        crate::projects::ProjectState {
            sync_off: true,
            ..Default::default()
        },
    );
    let main = e.create_in(vec![work.clone()]);
    *writer.0.lock() = Some(copy.path.clone());
    e.apply_setting(crate::setting_list::Change::TidyCopies(true));
    let before = git(&work, &["rev-parse", "HEAD"]);
    e.git_by(copy.path.clone(), Some(Op::Integrate), Some(id.clone()));
    let (end, _) = ended(&rt, &mut rx);
    action_ended(&rt, &mut rx, &Op::Integrate);
    settled(&rt, &e, &id);
    assert!(copy.path.exists(), "new committed work prevents tidying");
    assert!(
        !work.join("later.txt").exists(),
        "only the pinned revision was integrated"
    );
    assert_eq!(
        std::fs::read_to_string(copy.path.join("later.txt")).unwrap(),
        "new work after requested merge"
    );
    assert!(
        e.conversations()
            .iter()
            .find(|m| m.id == id)
            .unwrap()
            .in_copy()
            .is_some()
    );
    assert_eq!(end.resolved, ["a.txt"]);
    assert_eq!(
        end.both,
        [("logo.png".into(), Some("logo.copy.png".into()))]
    );
    assert_eq!(
        std::fs::read_to_string(work.join("a.txt")).unwrap(),
        "top\nours\ncopy\nbottom\n"
    );
    assert_eq!(
        std::fs::read(work.join("logo.copy.png")).unwrap(),
        b"\0copy"
    );
    assert_eq!(end.folder.as_deref(), Some(copy.repo.as_path()));
    let undo = end.undo.clone().expect("Undo");
    e.git_from(
        copy.repo.clone(),
        undo.clone(),
        Some(id.clone()),
        copy.path.clone(),
    );
    action_ended(&rt, &mut rx, &undo);
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), before);
    assert_eq!(std::fs::read(work.join("logo.png")).unwrap(), b"\0ours");
    assert!(!work.join("logo.copy.png").exists());
    settled(&rt, &e, &id);
    settled(&rt, &e, &main.id);
}

/// This state does not depend on a previous integration or its Undo: the main branch has
/// simply changed the same lines since the copy forked from it.
fn main_changes(work: &Path) {
    std::fs::write(work.join("a.txt"), "top\nmain after cut\nbottom\n").unwrap();
    git(
        work,
        &[
            "commit",
            "--quiet",
            "-am",
            "main before interrupted integration",
        ],
    )
    .unwrap();
}

#[test]
fn a_copys_conflicted_merge_recovers_from_its_probe_and_undo_preserves_later_work() {
    in_copy(fixture::Base::Local, |rt, e, rx, work, id, copy| {
        main_changes(work);
        let before = git(work, &["rev-parse", "HEAD"]);
        let remote = work.parent().unwrap().join("remote.git");
        let remote_before = git(&remote, &["rev-parse", "main"]);
        interrupted_copy(rt, e, copy, id);
        // Merely looking at the copy must recover the principal even with syncing off.
        e.git(copy.path.clone(), None);
        let (recovered, _) = ended(rt, rx);
        assert!(matches!(
            recovered.said,
            SyncSaid::Synced {
                integrated: true,
                pushed: false,
                ..
            }
        ));
        assert_eq!(recovered.folder.as_deref(), Some(copy.repo.as_path()));
        assert!(
            std::fs::read_to_string(work.join("a.txt"))
                .unwrap()
                .contains("copy")
        );
        assert_eq!(git(&remote, &["rev-parse", "main"]), remote_before);
        std::fs::write(work.join("later.txt"), "user work after recovery").unwrap();
        let undo = recovered.undo.clone().expect("recovered merge Undo");
        e.git_from(
            copy.repo.clone(),
            undo.clone(),
            Some(id.to_owned()),
            copy.path.clone(),
        );
        action_ended(rt, rx, &undo);
        assert_eq!(git(work, &["rev-parse", "HEAD"]), before);
        assert_eq!(
            std::fs::read(work.join("a.txt")).unwrap(),
            b"top\nmain after cut\nbottom\n"
        );
        assert_eq!(
            std::fs::read_to_string(work.join("later.txt")).unwrap(),
            "user work after recovery"
        );
    });
}

#[test]
fn a_copys_recovery_rejects_work_committed_after_the_interrupted_request() {
    in_copy(fixture::Base::Local, |rt, e, rx, work, id, copy| {
        main_changes(work);
        let before = git(work, &["rev-parse", "HEAD"]);
        std::fs::write(work.join("later.txt"), "user work after recovery").unwrap();
        interrupted_copy(rt, e, copy, id);
        std::fs::write(
            copy.path.join("a.txt"),
            "top\ncopy committed later\nbottom\n",
        )
        .unwrap();
        git(
            &copy.path,
            &[
                "commit",
                "--quiet",
                "-am",
                "later work needs another integration request",
            ],
        )
        .unwrap();
        e.git(copy.path.clone(), None);
        let (changed, _) = ended(rt, rx);
        assert!(matches!(changed.said, SyncSaid::Failed(_)));
        assert_eq!(git(work, &["rev-parse", "HEAD"]), before);
        assert!(!rt.block_on(alpaa_git::under_way(work)));
        assert_eq!(
            std::fs::read_to_string(work.join("later.txt")).unwrap(),
            "user work after recovery"
        );
    });
}

/// The remote's divergent commit and the copied commit are already in the fixture, on files of
/// their own (resolving is covered by the conflicted copy above). A rebase must rewrite the
/// copied commit, yet the requested action succeeds; the merge fetched nothing, so the sync
/// fetches before it pushes: the user's pre-push hook runs once, never for a push the remote
/// would refuse.
#[test]
fn a_copys_success_survives_a_remote_rebase_that_rewrites_its_commit() {
    in_copy(fixture::Base::Clean, |rt, e, rx, work, id, copy| {
        // Fixture configuration is a file, without another git process (the last value wins).
        let mut config = std::fs::OpenOptions::new()
            .append(true)
            .open(work.join(".git/config"))
            .unwrap();
        std::io::Write::write_all(&mut config, b"[pull]\n\trebase = true\n").unwrap();
        // Git runs a hook from the top of the working tree: a path of its own there, which no
        // character of the temporary folder's name can break.
        let pushes = work.join(".git/pushes");
        let hooks = work.join(".git/no-hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::write(
            hooks.join("pre-push"),
            "#!/bin/sh\necho pushed >> .git/pushes\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                hooks.join("pre-push"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        e.set_project(&copy.repo, crate::projects::ProjectState::default());
        e.git_by(copy.path.clone(), Some(Op::Integrate), Some(id.to_owned()));
        action_ended(rt, rx, &Op::Integrate);
        assert_eq!(
            std::fs::read_to_string(&pushes).unwrap(),
            "pushed\n",
            "one push, after the fetch"
        );
        let remote = work.parent().unwrap().join("remote.git");
        assert_eq!(
            git(&remote, &["rev-parse", "main"]),
            git(work, &["rev-parse", "HEAD"])
        );
        assert!(git(work, &["merge-base", "--is-ancestor", &copy.branch, "HEAD"]).is_none());
        assert_eq!(
            std::fs::read_to_string(work.join("c.txt")).unwrap(),
            "copy\n"
        );
    });
}
