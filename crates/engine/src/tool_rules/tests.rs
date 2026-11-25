use super::*;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Claude Code's memories of the folder, each once whatever the account, its index aside; a
/// tool's file beside the shared one, unless it only points to it.
#[test]
fn the_rules_kept_in_one_tool_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("work").join("my app");
    // A repository of its own: Claude Code keys the memory on it.
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    let project = claude_project(&folder);
    assert!(project.ends_with("-work-my-app"), "{project}");
    let (one, two) = (dir.path().join("claude-1"), dir.path().join("claude-2"));
    let memory = "---\nname: no-dots\ndescription: \"Never a middle dot\"\ntype: feedback\n---\nUse a comma instead of a middle dot.\n";
    for claude in [&one, &two] {
        let at = claude.join("projects").join(&project).join("memory");
        write(&at.join("MEMORY.md"), "- [No dots](no-dots.md)\n");
        write(&at.join("no-dots.md"), memory);
    }
    write(
        &two.join("projects")
            .join(&project)
            .join("memory")
            .join("plain.md"),
        "Run the tests before each commit.",
    );
    // What a memory learned of the user himself stays out.
    write(
        &one.join("projects")
            .join(&project)
            .join("memory")
            .join("me.md"),
        "---\nname: me\ntype: user\n---\nThe user is a designer.\n",
    );
    let claude = [one, two];
    let look = || found(&folder, &claude, read_shared(&folder).map(lf).as_deref());
    let rules = look();
    let titles: Vec<&str> = rules.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["no-dots", "plain"]);
    assert_eq!(rules[0].about, "Never a middle dot");
    assert_eq!(rules[0].text, "Use a comma instead of a middle dot.");
    // Without the shared file, a tool's own file is the project's instructions.
    write(&folder.join("CLAUDE.md"), "Always answer in French.\n");
    assert_eq!(look().len(), 2);
    write(&folder.join(SHARED), "# Rules\r\n\r\nKeep it calm.\r\n");
    write(&folder.join("GEMINI.md"), "@AGENTS.md\n");
    write(&folder.join("CLAUDE.local.md"), "My own shortcuts.\n");
    // A pointer, then a rule of its own (line ends of Windows): the rule, in line feeds.
    write(
        &folder.join(".github/copilot-instructions.md"),
        "@AGENTS.md\r\nUse pnpm.\r\nNever npm.\r\n",
    );
    let rules = look();
    let tools: Vec<(&str, &str)> = rules
        .iter()
        .filter(|r| r.source == Source::ToolFile)
        .map(|r| (r.title.as_str(), r.text.as_str()))
        .collect();
    assert_eq!(
        tools,
        [
            ("CLAUDE.md", "Always answer in French."),
            (".github/copilot-instructions.md", "Use pnpm.\nNever npm."),
        ],
        "a pointer alone, and a personal file, are no rules"
    );
}

/// Two folders of one repository share Claude Code's memory: offered once, for the first.
#[test]
fn a_memory_two_folders_share_is_offered_once() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let sub = repo.join("web");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(&sub).unwrap();
    let claude = dir.path().join("claude");
    let memory = claude
        .join("projects")
        .join(claude_project(&repo))
        .join("memory");
    write(
        &memory.join("tests.md"),
        "Run the tests before each commit.",
    );
    let judge = judge::Judge::new(&dir.path().join("data"));
    let (shown, _) = rules_in(&[repo.clone(), sub], &[claude], &judge);
    let folders: Vec<&Path> = shown.iter().map(|r| r.folder.as_path()).collect();
    assert_eq!(folders, [repo.as_path()]);
}

/// Rules go at the end of the shared file, each under its heading, the file's line ends kept;
/// Undo puts it back while it holds what a1pa wrote, and leaves a file changed since.
#[test]
fn rules_are_added_to_the_shared_file_and_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let rule = |title: &str, about: &str, text: &str| ToolRule {
        source: Source::ClaudeMemory,
        title: title.into(),
        about: about.into(),
        text: text.into(),
        path: dir.path().join(title),
        folder: dir.path().into(),
    };
    let rules = [
        rule("no-dots", "Never a middle dot", "Use a comma.\n"),
        rule("tests", "", "Run them."),
    ];
    let added = add::add(dir.path(), &rules).unwrap();
    let path = dir.path().join(SHARED);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "## Never a middle dot\n\nUse a comma.\n\n## tests\n\nRun them.\n"
    );
    assert!(add::undo(&added).unwrap());
    assert!(!path.exists(), "made by the gesture, gone with its Undo");
    std::fs::write(&path, "# Rules\r\n\r\nKeep it calm.\r\n").unwrap();
    let added = add::add(dir.path(), &rules[1..]).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "# Rules\r\n\r\nKeep it calm.\r\n\r\n## tests\r\n\r\nRun them.\r\n"
    );
    std::fs::write(&path, "changed by the user").unwrap();
    assert!(!add::undo(&added).unwrap());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "changed by the user"
    );
}

/// A model hearing each judgment, answering with the numbers it is given, in turn.
struct Judging {
    asks: Arc<parking_lot::Mutex<Vec<String>>>,
    replies: Arc<parking_lot::Mutex<Vec<&'static str>>>,
}

impl alpaa_core::Provider for Judging {
    fn caps(&self, model: &str) -> alpaa_core::Caps {
        crate::demo::DemoProvider {
            pace: std::time::Duration::from_millis(1),
        }
        .caps(model)
    }

    fn call(
        &self,
        ask: alpaa_core::Ask,
        _events: tokio::sync::mpsc::UnboundedSender<alpaa_core::Event>,
        _inbox: tokio::sync::mpsc::UnboundedReceiver<alpaa_core::Input>,
        _stop: tokio_util::sync::CancellationToken,
    ) -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
        self.asks.lock().push(ask.blocks[0].text.clone());
        let reply = self.replies.lock().remove(0);
        Box::pin(async move { alpaa_core::End::ok(reply) })
    }
}

use std::sync::Arc;

/// A light model judges which memories the shared file does not say yet, once: looked at again,
/// nothing is asked; a rule added goes from the offers and Undo brings it back, without asking;
/// a memory added since is the only one judged next. The shared file changed outside a1pa (a rule
/// it said taken out of it), every rule is judged again, in one call: the lost one is offered.
#[test]
fn a_light_model_judges_once_which_rules_the_shared_file_lacks() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let asks = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let replies = Arc::new(parking_lot::Mutex::new(vec!["2", "none", "1, 3"]));
    let provider: Arc<dyn alpaa_core::Provider> = Arc::new(Judging {
        asks: Arc::clone(&asks),
        replies: Arc::clone(&replies),
    });
    let (engine, _rx) = crate::Engine::start_on(
        rt.handle().clone(),
        crate::Options {
            paths: crate::config::Paths::in_dir(&dir.path().join("a1pa")),
            factory: Arc::new(move |_, _| Some(Arc::clone(&provider))),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let claude = dir.path().join("claude");
    for (id, kind, key, config_dir) in [
        (
            "k",
            crate::config::ConnectorKind::OpenaiApi,
            Some("sk".to_string()),
            None,
        ),
        (
            "c",
            crate::config::ConnectorKind::AnthropicAccount,
            None,
            Some(claude.clone()),
        ),
    ] {
        engine.add_connector(crate::config::ConnectorConfig {
            id: id.into(),
            kind,
            name: id.into(),
            key,
            base_url: None,
            config_dir,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
    }
    // At its start, the engine moves the Claude accounts' own sessions into the machine's Claude
    // Code folder and links them there (`join_claude_sessions`), in a test too: its pass ends
    // before this account's memories are written, so none of them is ever moved there.
    rt.block_on(engine.inner.sessions_joined());
    let folder = dir.path().join("app");
    // A repository of its own: Claude Code keys the memory on it. Without one, the key went up to
    // the first repository above the temporary folder (a home folder kept in git), and the
    // machine's own Claude Code memories of that project joined the rules judged.
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    write(
        &folder.join(SHARED),
        "# Rules\n\nUse a comma, never a middle dot.\n",
    );
    let memory = claude
        .join("projects")
        .join(claude_project(&folder))
        .join("memory");
    write(&memory.join("dots.md"), "No middle dot: a comma instead.");
    write(
        &memory.join("tests.md"),
        "Run the tests before each commit.",
    );
    let id = engine.create().id;
    engine.set_pick(
        &id,
        alpaa_core::Pick {
            connector: "k".into(),
            model: "gpt-6.1-sol".into(),
            effort: None,
            speed: None,
        },
    );
    engine.set_folders(&id, vec![folder.clone()]);
    let look = || rt.block_on(engine.instructions(&id)).rules;
    assert!(look().is_empty(), "nothing shown before it is judged");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let shown = loop {
        let rules = look();
        if !rules.is_empty() || std::time::Instant::now() > deadline {
            break rules;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let texts: Vec<&str> = shown.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["Run the tests before each commit."]);
    assert_eq!(asks.lock().len(), 1);
    assert!(
        asks.lock()[0].contains("1. dots\nNo middle dot"),
        "{}",
        asks.lock()[0]
    );
    let added = rt.block_on(engine.add_tool_rules(shown)).unwrap();
    assert!(look().is_empty());
    let undone = rt.block_on(engine.tool_rules_undo(added));
    assert_eq!((undone.put, undone.left), (1, 0));
    assert_eq!(look().len(), 1);
    assert_eq!(
        asks.lock().len(),
        1,
        "a look, an add and its Undo ask nothing"
    );
    write(&memory.join("pnpm.md"), "Use pnpm, never npm.");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while asks.lock().len() < 2 && std::time::Instant::now() < deadline {
        let _ = look();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(asks.lock().len(), 2, "the memory added since is judged");
    let second = asks.lock()[1].clone();
    assert!(
        second.contains("1. pnpm") && !second.contains("dots"),
        "{second}"
    );

    write(&folder.join(SHARED), "# Rules\n\nKeep the lines short.\n");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let shown = loop {
        let rules = look();
        if rules.len() == 2 || std::time::Instant::now() > deadline {
            break rules;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let texts: Vec<&str> = shown.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "No middle dot: a comma instead.",
            "Run the tests before each commit."
        ]
    );
    let _ = look();
    assert_eq!(asks.lock().len(), 3, "one call for the change");
    assert!(asks.lock()[2].contains("1. dots"), "{}", asks.lock()[2]);
    engine.shutdown();
}
