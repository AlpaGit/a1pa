use super::*;

fn template(name: &str, body: &str) -> Template {
    Template {
        name: name.into(),
        about: String::new(),
        model: None,
        body: body.into(),
    }
}

/// Every command is named in both languages and does something said in both; what is typed
/// finds it either way, case and accents aside.
#[test]
fn a_command_is_named_in_either_language() {
    for cmd in Cmd::all() {
        let n = names(cmd);
        assert_eq!(Cmd::named(n.fr), Some(cmd));
        assert_eq!(Cmd::named(n.en), Some(cmd));
        assert!(!cmd.about().is_empty());
    }
    assert_eq!(Cmd::named("Modèle"), Some(Cmd::Model));
    assert_eq!(Cmd::named("RÉGLAGES"), Some(Cmd::Settings));
    assert_eq!(Cmd::named("nothing"), None);
}

/// A command acts with its words; a template is expanded; anything else goes as a message, a
/// leading `//` as one `/`, a path as it is.
#[test]
fn a_line_runs_a_command_expands_a_template_or_goes_as_written() {
    let ts = [template(
        "review",
        "Review $1 then $2, all: $ARGUMENTS ($3) $HOME $0",
    )];
    assert_eq!(
        typed("/rename  Plan de migration ", &ts),
        Typed::Run(Cmd::Rename, "Plan de migration")
    );
    assert_eq!(typed("/fast", &ts), Typed::Run(Cmd::Fast, ""));
    assert_eq!(
        typed("/review a.rs b.rs", &ts),
        Typed::Template {
            text: "Review a.rs then b.rs, all: a.rs b.rs () $HOME $0".into(),
            model: None
        }
    );
    for line in [
        "/compact now",
        "/stop doing that",
        "/rename a title\non two lines",
        "hello /model",
        "/usr/bin/env",
        "/",
        "/ model",
    ] {
        assert_eq!(typed(line, &ts), Typed::Send(Cow::Borrowed(line)), "{line}");
    }
    assert_eq!(
        typed("//model is a word", &ts),
        Typed::Send("/model is a word".into())
    );
}

/// While the first word is typed, the list holds what starts with it: a1pa's commands by the
/// interface's name, or by the other one when only it matches (case and accents aside), then
/// templates, then the CLI's.
#[test]
fn the_list_filters_while_the_word_is_typed() {
    let ts = [template("revue", "x")];
    let commands = [
        // As Claude Code 2.1.319 announces it: `review` is another name of `code-review`.
        alpaa_connectors::OfferedCommand {
            name: "code-review".into(),
            description: "Review the current diff, or a PR number/branch/path target".into(),
            hint: String::new(),
            aliases: vec!["review".into()],
        },
        alpaa_connectors::OfferedCommand {
            name: "compact".into(),
            description: "Clear the history but keep a summary".into(),
            hint: String::new(),
            aliases: Vec::new(),
        },
    ];
    let cli = Cli {
        name: "Claude Code",
        commands: &commands,
        smart: false,
    };
    let names = |field: &str| {
        offered(field, &ts, cli).map(|l| l.into_iter().map(|o| o.name).collect::<Vec<_>>())
    };
    assert_eq!(
        names("/mod"),
        Some(vec![Cmd::Model.name().into(), "mode".into()])
    );
    assert_eq!(names("/modèle"), Some(vec!["modele".into()]));
    assert_eq!(
        names("/mode"),
        Some(vec!["mode".into(), Cmd::Model.name().into()]),
        "a name typed whole first"
    );
    assert_eq!(
        names("/sett"),
        Some(vec!["settle".into(), "settings".into()])
    );
    assert_eq!(
        names("/rev"),
        Some(vec!["reveil".into(), "revue".into(), "review".into()])
    );
    assert_eq!(names("/").map(|l| l.len()), Some(Cmd::all().count() + 3));
    // Smart-Compact on: the CLI's `/compact` is a1pa's to do, never offered nor run as typed.
    let smart = Cli { smart: true, ..cli };
    assert_eq!(offered("/comp", &ts, smart).map(|l| l.len()), Some(0));
    assert!(names("/comp").is_some_and(|l| l == ["compact"]));
    assert!(cli.runs("/compact") && cli.runs("/review 12") && !smart.runs("/compact"));
    assert!(!cli.runs("/nothing") && !cli.runs("//review") && !cli.runs("review"));
    assert!(cli.runs("/code-review"), "by its name as by its other one");
    assert_eq!(names("/code"), Some(vec!["code-review".into()]));
    assert_eq!(names("/model gpt"), None);
    assert_eq!(names("//mod"), None);
    assert_eq!(names("mod"), None);
    let list = offered("/review", &ts, cli).unwrap();
    assert_eq!(list[0].kind, Kind::Cli("Claude Code".into()));
    assert_eq!(completed(&list[0]), "/review ");
    let stop = offered("/sto", &ts, Cli::NONE).unwrap();
    assert_eq!(completed(&stop[0]), "/stop");
}

/// Templates are read where they are at each use: the config's, then a folder's of the same
/// name in its place; a header gives the description and the model; a file of another sort, or
/// named as one of a1pa's commands, is passed over.
#[test]
fn templates_are_read_from_the_config_and_the_folders() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let folder = dir.path().join("proj");
    let commands = config.join("commands");
    let local = folder.join(".a1pa").join("commands");
    std::fs::create_dir_all(&commands).unwrap();
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(
        commands.join("Review.md"),
        "---\ndescription: Review a file\nmodel: opus\n---\nReview $1 closely.\n",
    )
    .unwrap();
    std::fs::write(commands.join("plan.md"), "Write a plan for $ARGUMENTS\n").unwrap();
    std::fs::write(commands.join("model.md"), "shadowed").unwrap();
    std::fs::write(commands.join("notes.txt"), "not a template").unwrap();
    let ts = templates::templates(&config, &[]);
    assert_eq!(
        ts.iter()
            .map(|t| (t.name.as_str(), t.about.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plan", "Write a plan for $ARGUMENTS"),
            ("review", "Review a file")
        ]
    );
    assert_eq!(ts[1].model.as_deref(), Some("opus"));
    assert_eq!(ts[1].expand("lib.rs"), "Review lib.rs closely.");
    // Written since, in the folder: there at the next use, in the config's place.
    std::fs::write(local.join("plan.md"), "Plan here: $ARGUMENTS").unwrap();
    let ts = templates::templates(&config, &[folder]);
    assert_eq!(ts[0].expand("the move"), "Plan here: the move");
}

/// A palette's query that starts with `/` lists a1pa's commands its first word names, the words
/// after it kept for the one chosen; any other query is the palette's own.
#[test]
fn a_palette_finds_the_commands_by_their_names() {
    let (cmds, words) = in_palette("/theme clair").unwrap();
    assert_eq!((cmds, words), (vec![Cmd::Theme], "clair"));
    let (cmds, _) = in_palette("/").unwrap();
    assert_eq!(cmds.len(), Cmd::all().count());
    assert_eq!(in_palette("theme"), None);
    assert_eq!(in_palette("//theme"), None);
}

/// In a conversation's folders, the CLI's commands are those it announces there once read (the
/// user's and the folders' own among them), else those it announces at rest, as in a chat;
/// Smart-Compact on, none.
#[test]
fn the_clis_commands_follow_the_conversations_folders() {
    let command = |name: &str| alpaa_connectors::OfferedCommand {
        name: name.into(),
        ..Default::default()
    };
    let mut v = view("claude", crate::config::ConnectorKind::AnthropicAccount);
    v.commands = vec![command("context")];
    let here = std::path::PathBuf::from("project");
    v.in_folders = vec![crate::slash::FolderCommands {
        folders: vec![here.clone()],
        commands: vec![command("context"), command("pineapple")],
    }];
    let names = |folders: &[std::path::PathBuf], smart: bool| {
        let cli = Cli::of(Some(&v), smart, folders);
        cli.commands
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        names(std::slice::from_ref(&here), false),
        "context pineapple"
    );
    assert_eq!(
        names(&[std::path::PathBuf::from("elsewhere")], false),
        "context"
    );
    assert_eq!(
        names(&[], false),
        "context",
        "a chat: what it announces at rest"
    );
    assert_eq!(
        names(std::slice::from_ref(&here), true),
        "",
        "Smart-Compact on"
    );
}

fn view(id: &str, kind: crate::config::ConnectorKind) -> crate::ConnectorView {
    crate::ConnectorView {
        config: crate::config::ConnectorConfig {
            id: id.into(),
            kind,
            name: id.into(),
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        },
        link: crate::Link::Connected,
        usage: Default::default(),
        limited: None,
        limited_models: Default::default(),
        modes: Vec::new(),
        listing: None,
        cli: None,
        offered: Vec::new(),
        commands: Vec::new(),
        in_folders: Vec::new(),
        images: false,
        apart: false,
        follows_cli: false,
        usage_place: 0,
    }
}

/// A template's model is picked on the conversation's connector when it offers it (its choice
/// kept when it is that model already), else on another that does; one none offers changes
/// nothing.
#[test]
fn a_templates_model_is_picked_where_it_is_offered() {
    use crate::config::ConnectorKind;
    let views = [
        view("claude", ConnectorKind::AnthropicApi),
        view("openai", ConnectorKind::OpenaiApi),
    ];
    let claude = crate::connect::Offering::of(&views[0]).models();
    let openai = crate::connect::Offering::of(&views[1]).models();
    let (a, b) = (claude[0], claude[1]);
    let current = alpaa_core::Pick {
        connector: "claude".into(),
        model: a.into(),
        effort: Some("high".into()),
        speed: None,
    };
    let same = templates::pick_for(&a.to_uppercase(), Some(&current), &views).unwrap();
    assert_eq!(same, current, "already on it: the choice as it is");
    let other = templates::pick_for(b, Some(&current), &views).unwrap();
    assert_eq!(
        (other.connector.as_str(), other.model.as_str()),
        ("claude", b)
    );
    assert_eq!(other.effort, None);
    let elsewhere = templates::pick_for(openai[0], Some(&current), &views).unwrap();
    assert_eq!(elsewhere.connector, "openai");
    assert_eq!(
        templates::pick_for("no-such-model", Some(&current), &views),
        None
    );
}

/// The phone's page reads every command of the registry with the name of the text that says
/// what it does, in the table its texts come from.
#[test]
fn the_page_gets_every_command_with_its_words() {
    let page = for_page();
    let all = page.as_array().unwrap();
    assert_eq!(all.len(), Cmd::all().count());
    for c in all {
        let about = c["about"].as_str().unwrap();
        assert!(said::WORDS.iter().any(|(name, _, _)| *name == about), "{c}");
    }
    let model = all.iter().find(|c| c["cmd"] == "Model").unwrap();
    assert_eq!(
        (model["fr"].as_str(), model["words"].as_bool()),
        (Some("modele"), Some(true))
    );
}
