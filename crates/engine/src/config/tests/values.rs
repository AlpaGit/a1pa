//! What each key of the settings file reads and writes: the defaults never written, a
//! value a newer version wrote kept, the older forms read.

use super::*;

#[test]
fn newer_subagent_options_and_shapes_survive_changing_a_known_count() {
    let mut c =
        Config::parse("[subagents]\ntotal = 3\neach = 'automatic'\nfuture = 'keep'\n").unwrap();
    assert_eq!(c.subagents.total.map(std::num::NonZeroU32::get), Some(3));
    assert_eq!(c.subagents.each, None);
    let table: toml::Table =
        toml::from_str(&String::from_utf8(c.to_bytes().unwrap()).unwrap()).unwrap();
    assert_eq!(table["subagents"]["each"].as_str(), Some("automatic"));
    assert_eq!(table["subagents"]["future"].as_str(), Some("keep"));
    c.subagents.total = std::num::NonZeroU32::new(2);
    c.unknown.forget_subagents();
    let table: toml::Table =
        toml::from_str(&String::from_utf8(c.to_bytes().unwrap()).unwrap()).unwrap();
    assert_eq!(table["subagents"]["total"].as_integer(), Some(2));
    assert!(table["subagents"].get("each").is_none());
    assert_eq!(table["subagents"]["future"].as_str(), Some("keep"));
}

#[test]
fn the_switch_has_one_default_whether_built_or_read() {
    let built = SwitchConfig::default();
    let read: SwitchConfig = toml::from_str("enabled = true").unwrap();
    assert!(built.return_to_preferred && read.return_to_preferred);
    assert!(!built.enabled && read.enabled);
    let none: Config = toml::from_str("").unwrap();
    assert_eq!(none.switch, built);
}

/// The keys told apart from unknown ones are exactly those this version writes.
#[test]
fn the_known_keys_are_the_written_ones() {
    let full = Config {
        theme: ThemeChoice::Light,
        theme_colors: Some(ThemeColors::default()),
        language: crate::lang::LanguageChoice::English,
        git_panel: true,
        list_width: Some(320),
        agent_shell: crate::config::AgentShell::PowerShell,
        agent_apps_on_desktop: Some(true),
        default_pick: Some(Pick {
            connector: "a".into(),
            model: "m".into(),
            effort: None,
            speed: None,
        }),
        default_mode: alpaa_core::Mode::Auto,
        resume_turns: Some(false),
        review: Some(false),
        notifications: Some(false),
        long_cache: Some(true),
        auto_update: Some(false),
        tidy_copies: Some(true),
        auto_answers: Some(true),
        browser: crate::browser::preferences::Preferences(Some(toml::Value::Boolean(false))),
        subagents: crate::subchats::limits::Limits {
            total: std::num::NonZeroU32::new(3),
            each: std::num::NonZeroU32::new(1),
            a1pa_only: true,
        },
        handoff: Some(20_000),
        rules: "r".into(),
        switch: SwitchConfig {
            out: vec!["b".into()],
            paid: vec!["a".into()],
            week_line: Some(0.95),
            ..SwitchConfig::default()
        },
        redirects: vec![crate::redirect::ModelRedirect {
            from: "opus".into(),
            connector: "a".into(),
            model: "m".into(),
            effort: Some("high".into()),
            enabled: true,
            more: toml::Table::new(),
        }],
        connectors: vec![ConnectorConfig {
            id: "a".into(),
            kind: ConnectorKind::AnthropicApi,
            name: "n".into(),
            key: Some("k".into()),
            base_url: Some("u".into()),
            config_dir: Some("d".into()),
            server: Some(crate::config::ServerSettings {
                preset: Some("p".into()),
                protocol: alpaa_connectors::Protocol::Messages,
                headers: [("X-Title".to_string(), "a1pa".to_string())].into(),
                timeout: Some(60),
                models: vec![crate::config::ServerModelSettings {
                    id: "m".into(),
                    context: Some(1),
                    max_output: Some(1),
                    vision: Some(true),
                    tools: Some(true),
                    reasoning: Some(true),
                    efforts: vec!["high".into()],
                    speeds: vec!["fast".into()],
                    cache: Some(alpaa_connectors::CacheStyle::Explicit),
                }],
            }),
            agent: Some(crate::config::AgentSettings {
                preset: Some("gemini".into()),
                command: "gemini".into(),
                registry: Some("gemini".into()),
                protocol: Some(crate::config::AgentProtocol::Pi),
                args: vec!["--acp".into()],
                env: [("A".to_string(), "1".to_string())].into(),
                sensitive: vec!["A".into()],
                models: vec![crate::config::AgentModelSettings {
                    id: "m".into(),
                    name: Some("Model".into()),
                    efforts: vec!["high".into()],
                }],
                images: Some(true),
                profiles: vec![crate::config::AgentProfileSettings {
                    id: "spec".into(),
                    name: Some("Spec".into()),
                    about: Some("Plans first.".into()),
                }],
                profile: Some("spec".into()),
            }),
            cli: Some(crate::config::CliSettings {
                program: Some("claude-beta".into()),
                args: vec!["--chrome".into()],
                env: [("B".to_string(), "2".to_string())].into(),
                sensitive: vec!["B".into()],
            }),
            own_models: Some(crate::config::OwnModels {
                added: vec!["x".into()],
                names: [("m".to_string(), "Mine".to_string())].into(),
            }),
        }],
        prices: [(
            "m".to_string(),
            crate::prices::ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: None,
                cache_write: None,
            },
        )]
        .into_iter()
        .collect(),
        tui: TuiConfig {
            theme: TuiTheme::Terminal,
            links: Some(true),
            inline: true,
        },
        favorite_models: vec!["a/m".into()],
        hidden_models: vec!["a/n".into()],
        hidden_entries: vec!["phone".into()],
        text_scale: Some(110),
        put_away_days: Some(3),
        trash_settled_days: Some(90),
        list_grouping: Some(crate::sections::Grouping::Status),
        thread_view: Some(crate::fold::ThreadView::Turns),
        commit_model: Some(Pick {
            connector: "a".into(),
            model: "m".into(),
            effort: None,
            speed: None,
        }),
        goal_judge: Some(Pick {
            connector: "a".into(),
            model: "sonnet".into(),
            effort: None,
            speed: None,
        }),
        review_model: Some(Pick {
            connector: "a".into(),
            model: "opus".into(),
            effort: None,
            speed: None,
        }),
        image_order: vec!["a".into()],
        skills: BTreeMap::from([(
            "rust".to_string(),
            crate::skills::Setting::Known(crate::skills::Mode::Off),
        )]),
        signature: Some(crate::palette::Signature::Own(0x12abef)),
        phone: crate::config::PhoneConfig {
            relay: true,
            relay_address: Some("wss://relay.example".into()),
            lan: Some(true),
            listen: Some("100.64.0.1".into()),
        },
        dictation: crate::dictation::DictationConfig {
            model: Some("m".into()),
            language: Some("fr".into()),
            keep: Some(5),
            words: vec!["w".into()],
        },
        presets: vec![crate::presets::Preset {
            name: "Review".into(),
            connector: "c".into(),
            model: "m".into(),
            effort: Some("high".into()),
            speed: Some("fast".into()),
            mode: Some(alpaa_core::Mode::Plan),
            when: "a diff".into(),
            more: toml::Table::new(),
        }],
        agents: vec![crate::ready::Changed {
            name: "reviewer".into(),
            connector: Some("c".into()),
            model: Some("m".into()),
            effort: Some("high".into()),
            mode: Some(alpaa_core::Mode::Plan),
            when: Some("a diff".into()),
            hidden: true,
            more: toml::Table::new(),
        }],
        mcp: "[docs]\ncommand = \"docs-mcp\"\n".parse().unwrap(),
        unknown: Unknown::default(),
    };
    let toml::Value::Table(t) = toml::Value::try_from(&full).unwrap() else {
        panic!("a table")
    };
    let keys = |t: &toml::Table| {
        let mut k: Vec<String> = t.keys().cloned().collect();
        k.sort();
        k
    };
    let sorted = |l: &[&str]| {
        let mut k: Vec<String> = l.iter().map(|s| s.to_string()).collect();
        k.sort();
        k
    };
    assert_eq!(keys(&t), sorted(unknown::TOP));
    // The week's former line is read, never written.
    let switch: Vec<&str> = unknown::SWITCH
        .iter()
        .copied()
        .filter(|k| *k != "long_line")
        .collect();
    assert_eq!(keys(t["switch"].as_table().unwrap()), sorted(&switch));
    let first = t["connector"].as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(keys(first), sorted(unknown::CONNECTOR));
    let server = first["server"].as_table().unwrap();
    assert_eq!(keys(server), sorted(unknown::SERVER));
    let model = server["models"].as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(keys(model), sorted(unknown::SERVER_MODEL));
    for (name, known) in unknown::NESTED {
        assert_eq!(
            keys(first[name].as_table().unwrap()),
            sorted(known),
            "{name}"
        );
    }
    assert_eq!(keys(t["tui"].as_table().unwrap()), sorted(unknown::TUI));
    assert_eq!(keys(t["phone"].as_table().unwrap()), sorted(unknown::PHONE));
    assert_eq!(
        keys(t["dictation"].as_table().unwrap()),
        sorted(unknown::DICTATION)
    );
}

/// What a newer version wrote in `[tui]` survives: its keys, and a theme this version can't
/// read, which reads as the default without failing the file; a theme chosen here replaces it.
#[test]
fn a_newer_terminal_setting_survives_a_rewrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let text = r#"theme = "light"

[tui]
theme = "from-the-future"
links = "later"
inline = "later"
font = "later"
"#;
    fs::write(&path, text).unwrap();
    let mut c = Config::load(&path);
    assert!(!dir.path().join("config.toml.bad").exists(), "it reads");
    assert_eq!(c.theme, ThemeChoice::Light);
    assert_eq!(c.tui.theme, TuiTheme::A1pa);
    c.theme = ThemeChoice::Dark;
    c.write(&path).unwrap();
    let back: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back["tui"]["theme"].as_str(), Some("from-the-future"));
    assert_eq!(back["tui"]["font"].as_str(), Some("later"));
    assert_eq!(back["tui"]["links"].as_str(), Some("later"));
    assert_eq!(back["tui"]["inline"].as_str(), Some("later"));
    assert!(
        !c.tui.inline,
        "a value this version can't read is the full screen"
    );
    assert_eq!(Config::load(&path), c, "nothing doubled");
    // Chosen here: written as chosen, the newer value gone; the other key stays.
    c.tui.theme = TuiTheme::Terminal;
    c.unknown.forget_tui_theme();
    c.write(&path).unwrap();
    let back: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back["tui"]["theme"].as_str(), Some("terminal"));
    assert_eq!(back["tui"]["font"].as_str(), Some("later"));
    // The default chosen: nothing comes back from before.
    c.tui.theme = TuiTheme::A1pa;
    c.write(&path).unwrap();
    assert_eq!(Config::load(&path).tui.theme, TuiTheme::A1pa);
    let back: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back["tui"].get("theme"), None);
}

/// A price of the user's, in the file, replaces the built-in one for its model only.
#[test]
fn a_price_of_ones_own_reads_from_the_file() {
    let c: Config = toml::from_str(
        r#"
[prices."my-model"]
input = 1.5
output = 6.0
cache_read = 0.15
"#,
    )
    .unwrap();
    let p = c.prices["my-model"];
    assert_eq!(
        (p.input, p.output, p.cache_read, p.cache_write),
        (1.5, 6.0, Some(0.15), None)
    );
    let back = c.to_bytes().unwrap();
    assert!(
        String::from_utf8(back)
            .unwrap()
            .contains("[prices.my-model]")
    );
}

/// The signature color: the default is never written, each choice reads back as written, and
/// a value a newer version wrote survives a rewrite while the default is drawn.
#[test]
fn the_signature_reads_and_writes_back() {
    use crate::palette::{Preset, Signature};
    let none = Config::parse("").unwrap();
    assert_eq!(none.signature(), Signature::Preset(Preset::Pink));
    assert!(
        !String::from_utf8(none.to_bytes().unwrap())
            .unwrap()
            .contains("signature")
    );
    for (text, want) in [
        ("signature = \"blue\"", Signature::Preset(Preset::Blue)),
        ("signature = \"none\"", Signature::Off),
        ("signature = \"#FF0066\"", Signature::Own(0xff0066)),
        (
            "signature = \"aurora\"",
            Signature::Other(toml::Value::String("aurora".into())),
        ),
    ] {
        let c = Config::parse(text).unwrap();
        assert_eq!(c.signature(), want, "{text}");
        let back = String::from_utf8(c.to_bytes().unwrap()).unwrap();
        assert_eq!(Config::parse(&back).unwrap().signature(), want, "{back}");
    }
    let later = Config::parse("signature = \"aurora\"").unwrap();
    assert!(
        String::from_utf8(later.to_bytes().unwrap())
            .unwrap()
            .contains("\"aurora\"")
    );
    assert_eq!(
        later.signature().color(true),
        Signature::default().color(true)
    );
    // A value of another shape (a table a newer version wrote): the file still reads, nothing
    // is kept aside, and the value goes back as it was.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "theme = \"light\"\n\n[signature]\nhue = 12\n").unwrap();
    let c = Config::load(&path);
    assert!(!dir.path().join("config.toml.bad").exists());
    assert_eq!(c.theme, ThemeChoice::Light);
    assert_eq!(c.signature().color(true), Signature::default().color(true));
    c.write(&path).unwrap();
    let back: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back["signature"]["hue"].as_integer(), Some(12));
}

/// A switch written before there was a choice keeps the user's order, and loses the 90 % that
/// turning it on wrote for every account (the lines stand for it); a strategy a newer version
/// wrote reads as the default; the week's former default line follows the five hours'.
#[test]
fn an_older_switch_keeps_its_order_and_a_newer_strategy_reads_as_the_default() {
    let older = Config::parse(
        "[switch]\nenabled = true\norder = [\"a\"]\n[switch.window]\na = 0.9\nb = 0.8\n",
    )
    .unwrap();
    assert_eq!(older.switch.strategy, crate::chat::Strategy::MyOrder);
    assert_eq!(older.switch.window.len(), 1);
    let newer = Config::parse("[switch]\nenabled = true\nstrategy = \"later\"\n").unwrap();
    assert_eq!(newer.switch.strategy, crate::chat::Strategy::MostRoom);
    assert!(newer.switch.enabled);
    // 97 %, the week's line every file wrote by default, follows the five hours' now; a line
    // the user chose stays, one out of range is brought back into it.
    let lines = |text: &str| {
        let c = Config::parse(text).unwrap().switch;
        (c.short_line, c.week_line)
    };
    let text = "[switch]\nstrategy = \"most_room\"\nshort_line = 0.9\nlong_line = 0.97\n";
    assert_eq!(lines(text), (0.9, None));
    let text = "[switch]\nstrategy = \"most_room\"\nshort_line = 0.2\nlong_line = 0.95\n";
    assert_eq!(lines(text), (crate::config::LINE_MIN, Some(0.95)));
    // 97 % chosen since then is kept as chosen.
    let text = "[switch]\nstrategy = \"most_room\"\nweek_line = 0.97\n";
    assert_eq!(lines(text), (crate::chat::LINE, Some(0.97)));
    // A switch never turned on ran on no rule: it takes the default strategy.
    let never = Config::parse("[switch]\nenabled = false\n").unwrap();
    assert_eq!(never.switch.strategy, crate::chat::Strategy::MostRoom);
}

/// Colors of one's own left half written, or of another shape, leave the rest of the file as
/// it is read: no theme of one's own until both are colors, nothing kept aside.
#[test]
fn colors_half_written_leave_the_file_readable() {
    for text in [
        "theme = \"custom\"\nlanguage = \"french\"\n[theme_colors]\nbackground = \"#2e3440\"\n",
        "theme = \"custom\"\nlanguage = \"french\"\ntheme_colors = \"#2e3440\"\n",
    ] {
        let c = Config::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(c.theme, ThemeChoice::Custom);
        assert_eq!(c.language, crate::lang::LanguageChoice::French, "{text}");
        assert_eq!(c.custom_theme(), None);
    }
}
