//! An action tells its phases and the lines a hook writes, as they come.

use std::sync::Mutex;

use super::tests::{repo, rt};
use super::*;

#[test]
fn a_commit_tells_its_phases_and_its_hooks_words() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        // A pre-commit hook that writes on both streams, then a failing one.
        let hook = path.join(".git").join("hooks").join("pre-commit");
        std::fs::write(
            &hook,
            "#!/bin/sh\necho 'lint: 2 files'\necho 'format: ok' >&2\n",
        )
        .expect("hook");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
        std::fs::write(path.join("a.txt"), "changed\n").expect("write");
        let told = Mutex::new(Vec::new());
        let live = |p: Progress| told.lock().expect("lock").push(p);
        act_live(path, &Op::Commit("change".into()), &live)
            .await
            .expect("commit");
        let told = told.into_inner().expect("lock");
        assert_eq!(
            told[..2],
            [
                Progress::Phase(Phase::Staging),
                Progress::Phase(Phase::Committing)
            ]
        );
        let lines: Vec<&Progress> = told[2..].iter().collect();
        assert!(
            lines.contains(&&Progress::Line("lint: 2 files".into())),
            "{told:?}"
        );
        assert!(
            lines.contains(&&Progress::Line("format: ok".into())),
            "{told:?}"
        );

        // A hook that refuses: its words are the failure, and were told on the way.
        std::fs::write(&hook, "#!/bin/sh\necho 'lint: 1 error' >&2\nexit 1\n").expect("hook");
        std::fs::write(path.join("a.txt"), "again\n").expect("write");
        let failed = act(path, &Op::Commit("again".into())).await;
        assert_eq!(failed, Err(GitError::Failed("lint: 1 error".into())));
    });
}
