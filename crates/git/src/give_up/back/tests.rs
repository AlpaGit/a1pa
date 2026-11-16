use super::*;
use crate::run::git;

/// What a giving up cut halfway held is written back at the next try, over what a1pa left
/// there and nowhere else: a file someone wrote since stays theirs, the held version beside
/// it, said; a file moved aside goes back; the index entry held is put back. A list that does
/// not read whole writes nothing back and stays.
#[test]
fn what_was_held_goes_back_never_over_a_later_write() {
    let rt = crate::tests::rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let root = dir.path();
        if !crate::tests::repo(root).await {
            return;
        }
        let held_dir = root.join(".git").join(HELD);
        std::fs::create_dir_all(&held_dir).expect("held");
        std::fs::write(root.join("a.txt"), "mine\n").expect("write");
        let staged = git(root, &["hash-object", "-w", "a.txt"], crate::LOCAL)
            .await
            .expect("blob");
        // a1pa was cut once it had put the commit's version back.
        std::fs::write(root.join("a.txt"), "base\n").expect("write");
        for (n, bytes) in [&b"mine\n"[..], b"b mine\n", b"aside\n"].iter().enumerate() {
            std::fs::write(held_dir.join(n.to_string()), bytes).expect("copy");
        }
        let held = [
            (
                "a.txt",
                Kind::File,
                format!("100644 {}", staged.trim()),
                Print::of(b"base\n"),
            ),
            ("b.txt", Kind::File, String::new(), Print::of(b"op\n")),
            ("c.txt", Kind::Aside, String::new(), Print::Absent),
        ]
        .map(|(path, kind, entry, left)| Held {
            path: path.into(),
            kind,
            entry,
            left: vec![left],
        });
        list(&held_dir, &held).expect("listed");
        // Someone wrote b.txt since.
        std::fs::write(root.join("b.txt"), "later\n").expect("write");

        let (there, beside) = restore_held(root).await.expect("written back");
        assert!(there);
        assert_eq!(beside, [("b.txt".to_string(), "b.kept.txt".to_string())]);
        let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("read");
        assert_eq!(read("a.txt"), "mine\n");
        assert_eq!(
            (read("b.txt"), read("b.kept.txt")),
            ("later\n".into(), "b mine\n".into())
        );
        assert_eq!(read("c.txt"), "aside\n");
        let index = git(root, &["diff", "--cached", "--name-only"], crate::LOCAL)
            .await
            .expect("diff");
        assert_eq!(index.trim(), "a.txt", "staged as it was");
        assert!(!held_dir.exists());

        // A stop while copying a staged file never publishes its partial bytes. Someone
        // staged another version since: a holding that never reached it owns neither.
        std::fs::create_dir_all(&held_dir).expect("held");
        list(&held_dir, &held[..1]).expect("listed before holding");
        std::fs::write(held_dir.join("0.new"), b"mi").expect("partial copy");
        std::fs::write(root.join("a.txt"), b"later staged\n").expect("edit");
        git(root, &["add", "a.txt"], crate::LOCAL)
            .await
            .expect("add");
        std::fs::write(root.join("a.txt"), b"mine\n").expect("original intact");
        restore_held(root).await.expect("unfinished copy recovered");
        assert_eq!(read("a.txt"), "mine\n");
        assert_eq!(
            git(root, &["show", ":a.txt"], crate::LOCAL)
                .await
                .expect("index"),
            "later staged\n",
            "an unfinished holding does not restore an old index entry"
        );

        // A stop just after the backup moved back still has to restore the held index.
        std::fs::create_dir_all(&held_dir).expect("held");
        list(&held_dir, &held[..1]).expect("listed");
        std::fs::write(held_dir.join("0.back"), b"").expect("restore receipt");
        restore_held(root).await.expect("restore finished");
        assert_eq!(
            git(root, &["show", ":a.txt"], crate::LOCAL)
                .await
                .expect("index"),
            "mine\n"
        );

        // Old guards did not write a return receipt. Their form retains its original index
        // contract when a stop came after moving back but before restoring the staged entry.
        std::fs::write(root.join("a.txt"), b"later staged\n").expect("edit");
        git(root, &["add", "a.txt"], crate::LOCAL)
            .await
            .expect("add");
        std::fs::write(root.join("a.txt"), b"mine\n").expect("already returned");
        std::fs::create_dir_all(&held_dir).expect("held");
        list(&held_dir, &held[..1]).expect("listed");
        let manifest = held_dir.join(MANIFEST);
        let mut old = std::fs::read(&manifest).expect("list");
        old[0] = b'2';
        std::fs::write(manifest, old).expect("old form");
        restore_held(root).await.expect("old restore finished");
        assert_eq!(
            git(root, &["show", ":a.txt"], crate::LOCAL)
                .await
                .expect("index"),
            "mine\n"
        );

        // A cross-volume beside copy was published, but its source was not yet removed.
        std::fs::create_dir_all(&held_dir).expect("held");
        list(&held_dir, &held[..1]).expect("listed");
        std::fs::write(held_dir.join("0"), b"mine\n").expect("held source");
        std::fs::write(held_dir.join("0.beside"), b"a.kept2.txt")
            .expect("published beside receipt");
        std::fs::write(root.join("a.kept2.txt"), b"mine\n").expect("already published");
        std::fs::write(root.join("a.txt"), b"later user write\n").expect("later user write");
        let (_, beside) = restore_held(root).await.expect("beside finished");
        assert_eq!(beside, [("a.txt".to_string(), "a.kept2.txt".to_string())]);
        assert_eq!(
            (read("a.txt"), read("a.kept2.txt")),
            ("later user write\n".into(), "mine\n".into())
        );

        std::fs::create_dir_all(&held_dir).expect("held");
        std::fs::write(held_dir.join(MANIFEST), b"2\0F\0a.txt\0").expect("torn");
        assert_eq!(
            restore_held(root).await,
            Err(GitError::NotBack(HELD.into()))
        );
        assert!(held_dir.exists(), "kept for the next try");
    });
}
