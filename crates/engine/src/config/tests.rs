//! The settings file against real files in a temporary folder.
use std::fs;

use super::*;

mod values;

#[test]
fn round_trips_through_toml() {
    let c = Config {
        theme: ThemeChoice::Custom,
        theme_colors: Some(ThemeColors {
            background: "#1e1e2e".into(),
            accent: "#89b4fa".into(),
        }),
        language: crate::lang::LanguageChoice::French,
        git_panel: true,
        list_width: Some(320),
        agent_shell: crate::config::AgentShell::PowerShell,
        agent_apps_on_desktop: Some(true),
        default_pick: Some(Pick {
            connector: "a".into(),
            model: "m".into(),
            effort: Some("high".into()),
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
        rules: "I am Alpa.".into(),
        switch: SwitchConfig {
            enabled: true,
            order: vec!["a".into(), "b".into()],
            ..Default::default()
        },
        redirects: vec![crate::redirect::ModelRedirect {
            from: "opus".into(),
            connector: "a".into(),
            model: "gemini-4-neon".into(),
            effort: Some("xhigh".into()),
            enabled: true,
            more: toml::Table::new(),
        }],
        connectors: vec![ConnectorConfig {
            id: "a".into(),
            kind: ConnectorKind::AnthropicApi,
            name: "Perso".into(),
            key: Some("sk-ant-x".into()),
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        }],
        prices: Default::default(),
        tui: TuiConfig {
            theme: TuiTheme::Terminal,
            links: Some(false),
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
            lan: Some(false),
            listen: Some("100.64.0.1".into()),
        },
        dictation: crate::dictation::DictationConfig {
            model: Some("handy-computer/whisper-small-gguf".into()),
            language: Some("fr".into()),
            keep: Some(5),
            words: vec!["Kubernetes: kubernetis".into()],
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
        mcp: "[docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs-mcp\"]\n[web]\noff = true\n"
            .parse()
            .unwrap(),
        unknown: Unknown::default(),
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    c.write(&path).unwrap();
    assert_eq!(Config::read(&path), Some(c));
    assert!(fs::read_to_string(&path).unwrap().contains("[[connector]]"));
}

#[test]
fn an_unreadable_config_is_kept_aside_and_its_connectors_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    // A setting of the wrong type fails the whole file; each connector still reads.
    let text = r#"theme = 42
rules = "Be brief."

[[connector]]
id = "a"
kind = "anthropic-api"
name = "Perso"
key = "sk-ant-1"

[[connector]]
id = "b"
kind = "no-such-kind"
name = "?"
"#;
    fs::write(&path, text).unwrap();
    let c = Config::load(&path);
    assert_eq!(c.rules, "Be brief.");
    assert_eq!(c.theme, ThemeChoice::Dark);
    assert_eq!(c.connectors.len(), 1);
    assert_eq!(c.connectors[0].key.as_deref(), Some("sk-ant-1"));
    let kept = fs::read_to_string(dir.path().join("config.toml.bad")).unwrap();
    assert_eq!(kept, text);
    // Broken TOML: the defaults, the file kept aside all the same.
    fs::write(&path, "[[connector").unwrap();
    assert_eq!(Config::load(&path), Config::default());
    assert!(dir.path().join("config.toml.bad.2").exists());
    // Missing: the defaults, nothing kept aside.
    let none = dir.path().join("none.toml");
    assert_eq!(Config::load(&none), Config::default());
    assert!(!dir.path().join("none.toml.bad").exists());
}

/// A file whose whole does not read keeps a preset's and an agent's line at a mode a newer
/// version wrote, as the whole file would, with the rest of the line.
#[test]
fn a_salvaged_config_keeps_the_lines_at_a_newer_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let text = r#"theme = 42

[[preset]]
name = "Later"
connector = "a"
model = "m"
mode = "review"

[[agent]]
name = "explorer"
mode = "review"
effort = "low"
"#;
    fs::write(&path, text).unwrap();
    let c = Config::load(&path);
    assert!(
        dir.path().join("config.toml.bad").exists(),
        "it was salvaged"
    );
    assert_eq!(c.presets.len(), 1);
    assert_eq!(c.presets[0].mode, None);
    assert_eq!(c.presets[0].more["mode"].as_str(), Some("review"));
    assert_eq!(c.agents.len(), 1);
    assert_eq!(c.agents[0].effort.as_deref(), Some("low"));
    assert_eq!(c.agents[0].more["mode"].as_str(), Some("review"));
    let written = String::from_utf8(c.to_bytes().unwrap()).unwrap();
    assert_eq!(written.matches("mode = \"review\"").count(), 2, "{written}");
}

/// A file written by a newer version: what this one does not know survives a rewrite, in
/// place, and a connector of a kind it does not know neither fails the file nor goes away.
#[test]
fn what_a_newer_version_wrote_survives_a_rewrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let text = r#"theme = "light"
future = "kept"

[future_table]
depth = 3

[skills]
rust = "off"
deploy = "pinned"

[switch]
enabled = true
pace = 0.5

[[connector]]
id = "a"
kind = "anthropic-api"
name = "Perso"
key = "sk-ant-1"
color = "red"

[connector.cli]
program = "claude-beta"
later = true

[[connector]]
id = "s"
kind = "server"
name = "Mine"
base_url = "http://localhost:8000/v1"

[connector.server]
protocol = "chat"
pool = 4

[[connector.server.models]]
id = "qwen"
price = 2

[[connector.server.models]]
id = "other"
price = 3

[[connector]]
id = "b"
kind = "kind-from-the-future"
name = "Later"
token = "t"
"#;
    fs::write(&path, text).unwrap();
    let mut c = Config::load(&path);
    assert!(!dir.path().join("config.toml.bad").exists(), "it reads");
    assert_eq!(c.theme, ThemeChoice::Light);
    assert!(c.switch.enabled);
    assert_eq!(c.connectors.len(), 2);
    // A skill's mode this version does not know is followed as Auto.
    assert_eq!(c.skills["deploy"].mode(), crate::skills::Mode::Auto);
    assert_eq!(c.skills["rust"].mode(), crate::skills::Mode::Off);
    // A change made by this version, then the file written again.
    c.theme = ThemeChoice::Dark;
    c.connectors[0].name = "Home".into();
    c.connectors[1].server.as_mut().unwrap().timeout = Some(30);
    c.write(&path).unwrap();

    let back: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back["theme"].as_str(), Some("dark"));
    assert_eq!(back["future"].as_str(), Some("kept"));
    assert_eq!(back["future_table"]["depth"].as_integer(), Some(3));
    assert_eq!(back["switch"]["pace"].as_float(), Some(0.5));
    assert_eq!(back["switch"]["enabled"].as_bool(), Some(true));
    assert_eq!(back["skills"]["deploy"].as_str(), Some("pinned"));
    assert_eq!(back["skills"]["rust"].as_str(), Some("off"));
    let list = back["connector"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["name"].as_str(), Some("Home"));
    assert_eq!(list[0]["color"].as_str(), Some("red"));
    // A connector's own tables keep theirs too.
    assert_eq!(list[0]["cli"]["later"].as_bool(), Some(true));
    // A server's settings and its models keep theirs, model by model.
    assert_eq!(list[1]["server"]["pool"].as_integer(), Some(4));
    let models = list[1]["server"]["models"].as_array().unwrap();
    assert_eq!(models[0]["price"].as_integer(), Some(2));
    assert_eq!(models[1]["id"].as_str(), Some("other"));
    assert_eq!(models[1]["price"].as_integer(), Some(3));
    assert_eq!(list[2]["kind"].as_str(), Some("kind-from-the-future"));
    assert_eq!(list[2]["token"].as_str(), Some("t"));
    // And again: the same file, nothing doubled.
    assert_eq!(Config::load(&path), c);
    let again = Config::load(&path).to_bytes().unwrap();
    assert_eq!(
        String::from_utf8(again).unwrap(),
        fs::read_to_string(&path).unwrap()
    );

    // A connector removed takes its unknown keys with it; the unreadable one stays.
    c.connectors.clear();
    c.write(&path).unwrap();
    let back: toml::Table = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let list = back["connector"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"].as_str(), Some("b"));
}

/// The shared save (two processes on one folder) keeps what a newer version wrote as well.
#[test]
fn a_merged_save_keeps_what_a_newer_version_wrote() {
    let disk = Config::parse("future = \"kept\"\ntheme = \"light\"\n").unwrap();
    let mut ours = disk.clone();
    ours.theme = ThemeChoice::Dark;
    let merged = crate::sync::merge_config(Some(&disk), &ours, &disk);
    let text = String::from_utf8(merged.to_bytes().unwrap()).unwrap();
    assert!(text.contains("future = \"kept\""), "{text}");
    assert!(text.contains("theme = \"dark\""), "{text}");
}

/// A write of the settings, merged as the engine writes them (`ConfigWrite`).
fn save(saver: &std::sync::Arc<crate::saver::Saver>, path: &std::path::Path, c: &Config) {
    let merge: std::sync::Arc<dyn crate::saver::Merge> =
        std::sync::Arc::new(crate::sync::ConfigWrite {
            inner: std::sync::Weak::new(),
        });
    saver.put_shared(path.to_path_buf(), Vec::new(), c.to_bytes().unwrap(), merge);
}

/// The settings read at the start are what the saver knows of them: a change another process
/// writes after that read is merged into the first write, never written over.
#[test]
fn a_change_written_elsewhere_after_the_read_at_start_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let at_start = Config {
        theme: ThemeChoice::Light,
        ..Config::default()
    };
    at_start.write(&path).unwrap();
    let saver = crate::saver::Saver::inline();
    let mut ours = Config::load_known(&path, &saver);
    // Another process sets the theme; this one, the text's scale.
    let theirs = Config {
        theme: ThemeChoice::System,
        ..at_start
    };
    theirs.write(&path).unwrap();
    ours.text_scale = Some(110);
    save(&saver, &path, &ours);
    let disk = Config::read(&path).unwrap();
    assert_eq!(
        disk.theme,
        ThemeChoice::System,
        "the other process's change"
    );
    assert_eq!(disk.text_scale, Some(110));
}
