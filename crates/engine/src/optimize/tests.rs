use std::path::Path;

use super::*;

fn write(p: &Path, text: &str) {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(p, text).unwrap();
}

/// The files at a folder's root, then an `AGENTS.md` or `CLAUDE.md` of a sub-folder, largest
/// first; build output, dependencies and hidden folders are not looked into, nor too deep.
#[test]
fn instruction_files_are_found_at_the_root_and_below() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("AGENTS.md"), "aa");
    write(&root.join("CLAUDE.md"), "cccc");
    write(&root.join(".github/copilot-instructions.md"), "g");
    write(&root.join("crates/x/AGENTS.md"), "xxx");
    write(&root.join("node_modules/y/AGENTS.md"), "no");
    write(&root.join(".hidden/AGENTS.md"), "no");
    write(&root.join("a/b/c/d/AGENTS.md"), "too deep");
    write(&root.join("docs/MEMORY.md"), "not an instruction file");
    let got: Vec<(String, u64)> = found(&[root.to_path_buf()])
        .into_iter()
        .map(|f| (f.rel, f.bytes))
        .collect();
    assert_eq!(
        got,
        [
            ("CLAUDE.md".to_string(), 4),
            ("crates/x/AGENTS.md".to_string(), 3),
            ("AGENTS.md".to_string(), 2),
            (".github/copilot-instructions.md".to_string(), 1),
        ]
    );
    assert!(found(&[root.join("nowhere")]).is_empty());
}

/// A file too large is split: the decision log first (to `docs/DECISIONS.md`), then the longest
/// sections, until it fits; each moved section leaves its heading and a pointer, and heads its
/// own file one level up; a doc already there (whatever its case) is never written over; a
/// file that fits, or has no section, is left.
#[test]
fn a_large_file_is_split_into_docs_until_it_fits() {
    let line = "- a rule that matters for every task here\n";
    let text = format!(
        "# Rules\n\nKeep it short.\n\n## Code\n\n{}\n## Décisions\n\n{}\n## Style\n\nShort.\n",
        line.repeat(1_000),
        line.repeat(300)
    );
    assert!(text.len() as u64 > SPLIT_AT);
    let done = split(&text, &["docs/decisions.md".to_string()]).unwrap();
    assert!(done.kept.len() as u64 <= SPLIT_AT, "{}", done.kept.len());
    let names: Vec<&str> = done.docs.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["docs/CODE.md", "docs/DECISIONS-2.md"]);
    assert!(
        done.kept
            .contains("## Code\n\n[docs/CODE.md](docs/CODE.md)\n\n")
    );
    assert!(
        done.kept.contains("## Style\n\nShort.\n"),
        "what fits stays"
    );
    assert!(done.docs[0].1.starts_with("# Code\n"));
    // Without a doc in the way, the log goes to DECISIONS.md.
    let done = split(&text, &[]).unwrap();
    assert!(
        done.docs
            .iter()
            .any(|(n, b)| n == "docs/DECISIONS.md" && b.starts_with("# Décisions"))
    );
    assert_eq!(split("## Small\n\nfits.\n", &[]), None);
    assert_eq!(split(&"no heading\n".repeat(5_000), &[]), None);
    // A `## ` line in a fenced example is no heading; a section never becomes a file an agent
    // would load as its own instructions.
    let text = format!(
        "# Rules\n\n## Agents\n\n```sh\n## not a heading\n{}```\n",
        line.repeat(1_200)
    );
    let done = split(&text, &[]).unwrap();
    let names: Vec<&str> = done.docs.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["docs/AGENTS-2.md"]);
    assert!(done.docs[0].1.contains("## not a heading\n"));
}

/// The agent's message names the files, the docs split out, whether the folders are git
/// repositories of their own, and ends with the files as they were, joined as files are.
#[test]
fn the_agents_message_names_the_files() {
    let files = ["AGENTS.md".to_string(), "crates/x/CLAUDE.md".to_string()];
    let note = "[file AGENTS.md, 1.2 KB, kept at files/ab12.md]".to_string();
    let text = prompt(&Asked {
        files: &files,
        split: &["docs/CODE.md".to_string()],
        own_repo: false,
        before: std::slice::from_ref(&note),
    });
    assert!(text.contains("instruction files: AGENTS.md, crates/x/CLAUDE.md."));
    assert!(text.contains("docs/CODE.md"));
    assert!(text.contains("not git repositories of their own"));
    assert!(
        text.ends_with(&format!(
            "

{note}"
        )),
        "{text}"
    );
    let bare = prompt(&Asked {
        files: &files[..1],
        split: &[],
        own_repo: true,
        before: &[],
    });
    assert!(!bare.contains("docs/CODE.md") && !bare.contains("kept at"));
    assert!(bare.contains("git diff"));
}

/// A file that grew by a fifth, and 4 KB at least, within a day of when it was first measured
/// grows fast; a measure older than a day is taken again.
#[test]
fn a_file_that_grows_fast_is_told() {
    let sizes = Sizes::default();
    let f = |bytes| Found {
        folder: "C:/work".into(),
        rel: "AGENTS.md".into(),
        bytes,
    };
    const H: i64 = 3_600_000;
    assert_eq!(sizes.growing(&[f(20_000)], 0), None, "measured");
    assert_eq!(
        sizes.growing(&[f(24_000)], H),
        None,
        "a fifth is 4 000 B; 4 KB at least"
    );
    assert_eq!(sizes.growing(&[f(24_100)], 2 * H), Some(f(24_100)));
    assert_eq!(
        sizes.growing(&[f(30_000)], 25 * H),
        None,
        "a day later: measured again"
    );
    assert_eq!(sizes.growing(&[f(36_000)], 26 * H), Some(f(36_000)));
    let offered = Instructions {
        files: vec![f(36_000)],
        growing: Some(f(36_000)),
        ..Instructions::default()
    };
    assert_eq!(offered.offered(), Some(&f(36_000)));
    assert_eq!(
        said::offer(&offered, "Ctrl+K"),
        None,
        "no coding agent: nothing offered"
    );
}

fn swapped(put: usize, left: usize) -> Option<keep::Swapped> {
    Some(keep::Swapped { put, left })
}

/// What a work changed is put back as it was: an instruction file rewritten, a doc changed, a
/// doc made; a doc the work left alone stays; what they held then is kept in turn, so the same
/// gesture puts the work back, as often as asked.
#[test]
fn the_files_are_put_back_and_put_back_again() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = work.path().to_path_buf();
    let agents = root.join("AGENTS.md");
    let old = root.join("docs/OLD.md");
    let same = root.join("docs/SAME.md");
    let new = root.join("docs/sub/NEW.md");
    write(&agents, "long rules");
    write(&old, "old doc");
    write(&same, "untouched");
    write(&root.join("docs/picture.png"), "not markdown");
    let kept = Kept::new(data.path());
    assert!(!kept.has("c1"));
    let (files, docs) = (vec![agents.clone()], vec![root.join("docs")]);
    kept.keep("c1", &files, &docs, std::slice::from_ref(&root))
        .unwrap();
    assert!(kept.has("c1"));
    write(&agents, "short");
    write(&old, "changed doc");
    write(&new, "new doc");
    // The work ended a moment ago: every change is its own.
    let ended = Some(std::time::SystemTime::now());
    assert_eq!(kept.swap("c1", ended).unwrap(), swapped(3, 0));
    assert_eq!(std::fs::read_to_string(&agents).unwrap(), "long rules");
    assert_eq!(std::fs::read_to_string(&old).unwrap(), "old doc");
    assert!(!new.exists());
    assert_eq!(std::fs::read_to_string(&same).unwrap(), "untouched");
    assert!(root.join("docs/picture.png").exists());
    // Put back again, long after the work ended: the files the gesture wrote are not taken for
    // someone else's change.
    let long_ago = Some(std::time::SystemTime::UNIX_EPOCH);
    assert_eq!(kept.swap("c1", long_ago).unwrap(), swapped(3, 0));
    assert_eq!(std::fs::read_to_string(&agents).unwrap(), "short");
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "new doc");
    assert_eq!(std::fs::read_to_string(&same).unwrap(), "untouched");
    assert_eq!(kept.swap("c1", ended).unwrap(), swapped(3, 0));
    assert_eq!(std::fs::read_to_string(&same).unwrap(), "untouched");
    assert_eq!(
        kept.swap("c2", None).unwrap(),
        None,
        "nothing kept for another"
    );
    // Known again by a later run.
    let again = Kept::new(data.path());
    again.load();
    assert!(again.has("c1"));
}

/// A file changed after the work ended (by the user, another conversation) is left as it is,
/// and counted; the others are put back.
#[test]
fn a_file_changed_after_the_work_is_left() {
    let data = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let root = work.path().to_path_buf();
    let (agents, claude) = (root.join("AGENTS.md"), root.join("CLAUDE.md"));
    write(&agents, "long rules");
    write(&claude, "long claude");
    let kept = Kept::new(data.path());
    let files = vec![agents.clone(), claude.clone()];
    kept.keep("c1", &files, &[], std::slice::from_ref(&root))
        .unwrap();
    write(&agents, "short");
    write(&claude, "short claude");
    let ended = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
    // The work's change, written while it ran.
    std::fs::File::options()
        .write(true)
        .open(&agents)
        .unwrap()
        .set_modified(ended)
        .unwrap();
    assert_eq!(kept.swap("c1", Some(ended)).unwrap(), swapped(1, 1));
    assert_eq!(std::fs::read_to_string(&agents).unwrap(), "long rules");
    assert_eq!(std::fs::read_to_string(&claude).unwrap(), "short claude");
}

/// One work at a time on a folder: a second claim waits for the first to be dropped.
#[test]
fn a_folder_is_claimed_once() {
    let data = tempfile::tempdir().unwrap();
    let kept = Kept::new(data.path());
    let claim = kept.claim(&["/p".into(), "/r".into()]);
    assert!(claim.is_some());
    assert!(
        kept.claim(&["/q".into(), "/r".into()]).is_none(),
        "one folder in common"
    );
    assert!(kept.claim(&["/q".into()]).is_some());
    drop(claim);
    assert!(kept.claim(&["/p".into()]).is_some());
}
