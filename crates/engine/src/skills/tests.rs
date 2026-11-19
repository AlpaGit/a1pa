use super::*;

fn own(text: &str) -> Skill {
    parse(text, Some(Path::new("/skills/x"))).expect("a skill")
}

fn given(skills: &[Skill]) -> Vec<Given<'_>> {
    skills
        .iter()
        .map(|skill| Given {
            skill,
            unbound: false,
        })
        .collect()
}

/// The user's own skill replaces a built-in one of its name; one with no header is left out,
/// and one whose header names nothing takes its folder's name.
#[test]
fn the_users_own_skill_replaces_a_built_in_one() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        std::fs::create_dir_all(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join(name).join("SKILL.md"), text).unwrap();
    };
    write(
        "rust",
        "---\nname: rust\ndescription: Mine.\n---\n\nMy Rust.\n",
    );
    write(
        "deploy",
        "---\nname: deploy\ndescription: Ship it.\nalways: true\n---\n",
    );
    write("unnamed", "---\ndescription: Named by its folder.\n---\n");
    write("broken", "no header here");
    let all = all(dir.path());
    let rust = all.iter().find(|s| s.name == "rust").unwrap();
    assert!(rust.own() && rust.description == "Mine.");
    assert_eq!(all.iter().filter(|s| s.name == "rust").count(), 1);
    assert!(all.iter().any(|s| s.name == "deploy" && s.always));
    assert!(all.iter().any(|s| s.name == "unnamed" && s.own()));
    assert!(!all.iter().any(|s| s.name == "broken"));
}

/// The built-in skills' conditions: present where the folders tell the work (with the file
/// that tells it), offered where nothing tells it, absent where the folders tell it is other
/// work; the user's mode wins.
#[test]
fn each_skill_has_its_state() {
    let skill = |name: &str| {
        BUILT_IN
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, t)| parse(t, None))
            .unwrap()
    };
    let rust_facts = [Arc::new(Facts {
        name: "a1pa".into(),
        rust: Some("Cargo.toml".into()),
        code: Some("src/main.rs".into()),
        files: vec!["Cargo.toml".into(), "src/main.rs".into()],
        ..Facts::default()
    })];
    let other_facts = [Arc::new(Facts {
        name: "notes".into(),
        ..Facts::default()
    })];
    let python_facts = [Arc::new(Facts {
        name: "tool".into(),
        code: Some("main.py".into()),
        files: vec!["main.py".into()],
        ..Facts::default()
    })];
    let python_repo = Situation {
        folders: true,
        coding: true,
        windows: true,
        review: true,
        asks: true,
        leads: false,
        cutover: Cutover::None,
        facts: &python_facts,
    };
    let chat = Situation {
        folders: false,
        coding: false,
        windows: true,
        review: false,
        asks: false,
        leads: false,
        cutover: Cutover::None,
        facts: &[],
    };
    let rust_repo = Situation {
        folders: true,
        coding: true,
        windows: true,
        review: true,
        asks: true,
        leads: false,
        cutover: Cutover::None,
        facts: &rust_facts,
    };
    let other_repo = Situation {
        folders: true,
        coding: false,
        windows: true,
        review: true,
        asks: true,
        leads: false,
        cutover: Cutover::None,
        facts: &other_facts,
    };
    // A hard cutover: the project's or the feature's skill, never both, whatever the mode.
    for (cut, project, feature) in [
        (Cutover::None, State::Absent, State::Absent),
        (Cutover::Project, State::Present, State::Absent),
        (Cutover::Feature, State::Absent, State::Present),
    ] {
        let s = Situation {
            cutover: cut,
            ..rust_repo
        };
        assert_eq!(state(&skill("hardcutover"), Mode::Off, &s).0, project);
        assert_eq!(
            state(&skill("hardcutover-feature"), Mode::Auto, &s).0,
            feature
        );
    }
    let st = |name: &str, s: &Situation| state(&skill(name), Mode::Auto, s).0;
    assert_eq!(
        state(&skill("rust"), Mode::Auto, &rust_repo),
        (
            State::Present,
            Some(Reason {
                file: Some("Cargo.toml".into()),
                folder: "a1pa".into()
            })
        )
    );
    assert_eq!(st("rust", &chat), State::Offered);
    assert_eq!(st("rust", &python_repo), State::Absent);
    assert_eq!(st("frontend-design", &rust_repo), State::Absent);
    assert_eq!(st("frontend-design", &python_repo), State::Absent);
    // A folder with no code at all (a new, empty one) tells nothing of the task: as with no
    // folder, offered.
    assert_eq!(st("frontend-design", &other_repo), State::Offered);
    assert_eq!(st("rust", &other_repo), State::Offered);
    assert_eq!(st("testing", &rust_repo), State::Present);
    assert_eq!(st("testing", &other_repo), State::Offered, "never absent");
    assert_eq!(st("natural-writing", &chat), State::Present);
    assert_eq!(st("quiet-windows", &chat), State::Absent);
    assert_eq!(
        state(&skill("quiet-windows"), Mode::Auto, &other_repo).1,
        Some(Reason {
            file: None,
            folder: "notes".into()
        })
    );
    assert_eq!(st("windows-shell", &rust_repo), State::Present);
    assert_eq!(st("windows-shell", &other_repo), State::Absent);
    assert_eq!(st("agents-md", &rust_repo), State::Absent);
    assert_eq!(st("parallel-agents", &rust_repo), State::Offered);
    // The adversarial review follows its setting (the conversation's choice, else the global).
    assert_eq!(st("adversarial-review", &rust_repo), State::Present);
    assert_eq!(st("adversarial-review", &chat), State::Absent);
    // Decisions go through the `ask` tool: present where the turns take it.
    assert_eq!(st("decisions", &rust_repo), State::Present);
    assert_eq!(st("decisions", &chat), State::Absent);
    // Leading work through other chats: present once the conversation has started one.
    assert_eq!(st("orchestrator", &rust_repo), State::Offered);
    let leading = Situation {
        leads: true,
        ..chat
    };
    assert_eq!(st("orchestrator", &leading), State::Present);
    assert_eq!(
        state(&skill("orchestrator"), Mode::Off, &leading).0,
        State::Absent
    );
    assert_eq!(
        state(&skill("rust"), Mode::Off, &rust_repo),
        (State::Absent, None)
    );
    assert_eq!(
        state(&skill("rust"), Mode::Present, &chat),
        (State::Present, None)
    );
    // The user's own: always, by its paths (braces too), or offered.
    let mine = own("---\nname: py\ndescription: d\npaths: [\"**/*.{rs,toml}\"]\n---\n");
    assert_eq!(
        state(&mine, Mode::Auto, &rust_repo).1,
        Some(Reason {
            file: Some("Cargo.toml".into()),
            folder: "a1pa".into()
        })
    );
    // Nothing matched: the agent still weighs it by its own paths.
    assert_eq!(state(&mine, Mode::Auto, &other_repo).0, State::Offered);
    assert_eq!(state(&mine, Mode::Auto, &chat).0, State::Offered);
}

/// The skills an agent gets are written once in a folder of their own, the same set sharing it,
/// as a plugin holding `skills/<name>/SKILL.md`.
#[test]
fn a_set_of_skills_is_written_once() {
    let dir = tempfile::tempdir().unwrap();
    let all = all(&dir.path().join("none"));
    let some = given(&all[..2]);
    let root = materialize(dir.path(), &some).expect("written");
    assert!(root.ends_with("a1pa"));
    let file = root.join("skills").join(&all[0].name).join("SKILL.md");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), all[0].text);
    assert_eq!(materialize(dir.path(), &some), Some(root.clone()));
    assert_ne!(materialize(dir.path(), &given(&all[..3])), Some(root));
    assert_eq!(materialize(dir.path(), &[]), None);
}

/// Several calls writing the same set at once leave it whole, each skill in it; a set cut short
/// (its folder there, not marked whole) is written again; a name a folder cannot take is left
/// out, never written elsewhere, and the others still go.
#[test]
fn a_set_written_at_once_by_many_calls_is_whole() {
    let dir = tempfile::tempdir().unwrap();
    let all = all(&dir.path().join("none"));
    let some = given(&all);
    let roots: Vec<Option<std::path::PathBuf>> = std::thread::scope(|t| {
        let calls: Vec<_> = (0..6)
            .map(|_| t.spawn(|| materialize(dir.path(), &some)))
            .collect();
        calls.into_iter().map(|c| c.join().unwrap()).collect()
    });
    let root = roots[0].clone().expect("written");
    assert!(roots.iter().all(|r| r.as_ref() == Some(&root)));
    for s in &all {
        let file = root.join("skills").join(&s.name).join("SKILL.md");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            s.text,
            "{}",
            s.name
        );
    }
    // Cut short: a skill's file gone and the mark with it.
    let set = root.parent().unwrap();
    std::fs::remove_file(set.join(".whole")).unwrap();
    std::fs::remove_dir_all(root.join("skills").join(&all[0].name)).unwrap();
    assert_eq!(materialize(dir.path(), &some), Some(root.clone()));
    assert!(
        root.join("skills")
            .join(&all[0].name)
            .join("SKILL.md")
            .is_file()
    );
    let bad = own("---\nname: ../../escape\ndescription: x\n---\nbody\n");
    let with_bad = [
        some[0],
        Given {
            skill: &bad,
            unbound: false,
        },
    ];
    let kept = materialize(dir.path(), &with_bad).expect("the valid one goes");
    assert!(kept.join("skills").join(&all[0].name).is_dir());
    assert!(!dir.path().join("escape").exists());
    assert!(!dir.path().join("skills").join("escape").exists());
}

/// A skill of the user's own goes with the files beside its `SKILL.md`; one changed makes a new
/// set; one wanted whatever the files goes without the `paths` of its header.
#[test]
fn a_users_skill_goes_with_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let mine = dir.path().join("mine").join("deploy");
    std::fs::create_dir_all(mine.join("scripts")).unwrap();
    std::fs::write(
        mine.join("SKILL.md"),
        "---\nname: deploy\ndescription: d\npaths: [\"*.tf\"]\n---\nRun scripts/go.sh.\n",
    )
    .unwrap();
    std::fs::write(mine.join("scripts/go.sh"), "echo go").unwrap();
    let skills = all(&dir.path().join("mine"));
    let deploy = skills.iter().find(|s| s.name == "deploy").unwrap();
    let data = dir.path().join("data");
    let bound = [Given {
        skill: deploy,
        unbound: false,
    }];
    let root = materialize(&data, &bound).unwrap();
    let there = root.join("skills/deploy");
    assert_eq!(
        std::fs::read_to_string(there.join("scripts/go.sh")).unwrap(),
        "echo go"
    );
    assert!(
        std::fs::read_to_string(there.join("SKILL.md"))
            .unwrap()
            .contains("paths")
    );
    std::fs::write(mine.join("scripts/go.sh"), "echo gone further").unwrap();
    let again = materialize(&data, &bound).unwrap();
    assert_ne!(again, root, "a changed file makes a new set");
    assert_eq!(
        std::fs::read_to_string(again.join("skills/deploy/scripts/go.sh")).unwrap(),
        "echo gone further"
    );
    let unbound = materialize(
        &data,
        &[Given {
            skill: deploy,
            unbound: true,
        }],
    )
    .unwrap();
    let text = std::fs::read_to_string(unbound.join("skills/deploy/SKILL.md")).unwrap();
    assert_eq!(
        text,
        "---\nname: deploy\ndescription: d\n---\nRun scripts/go.sh.\n"
    );
}
