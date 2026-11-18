use std::sync::Arc;

use alpaa_core::{Mode, Pick};

use super::*;
use crate::config::Paths;
use crate::{Options, demo};

fn engine() -> (tokio::runtime::Runtime, tempfile::TempDir, Engine) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (e, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.add_connector(demo::connector());
    (rt, dir, e)
}

fn pick(effort: &str) -> Pick {
    Pick {
        connector: demo::connector().id,
        model: demo::MODEL.into(),
        effort: Some(effort.into()),
        speed: None,
    }
}

fn meta(e: &Engine, id: &str) -> crate::conversations::Meta {
    e.conversations().into_iter().find(|m| m.id == id).unwrap()
}

fn names(e: &Engine) -> Vec<String> {
    e.config().presets.into_iter().map(|p| p.name).collect()
}

/// A preset saved from a conversation keeps its choice, its mode too (the same choice saved again
/// is that preset); applied to another conversation it writes those values, and is forgotten:
/// what changes after leaves the preset as it was. With no conversation shown, it sets what new
/// ones start on.
#[test]
fn a_preset_writes_its_values_and_is_forgotten() {
    let (_rt, _dir, e) = engine();
    let from = e.create().id;
    e.set_pick(&from, pick("high"));
    e.set_mode(&from, Some(Mode::Plan));
    let name = e.save_preset(Some(&from)).unwrap();
    assert_eq!(e.save_preset(Some(&from)).unwrap(), name);
    e.edit_preset(&name, "Review".into(), "an independent review".into());

    let to = e.create().id;
    e.set_pick(&to, pick("low"));
    e.apply_preset(Some(&to), "Review");
    let m = meta(&e, &to);
    assert_eq!(m.pick, Some(pick("high")));
    assert_eq!(m.mode, Some(Mode::Full));

    e.set_effort(Some(&to), Some("medium".into()));
    let kept = &e.config().presets[0];
    assert_eq!(
        (kept.name.as_str(), kept.effort.as_deref()),
        ("Review", Some("high"))
    );
    assert_eq!(kept.when, "an independent review");

    e.set_config(|c| c.default_pick = Some(pick("low")));
    e.apply_preset(None, "Review");
    assert_eq!(e.config().default_pick, Some(pick("high")));
}

/// A name left empty, or another preset's, keeps the one it had; a preset removed comes back at
/// its place on undo, numbered when its name was taken meanwhile; one whose connector went is no
/// longer listed nor applied, and the agents read the usable ones with their notes, one line each.
#[test]
fn renames_removals_and_a_gone_connector() {
    let (_rt, _dir, e) = engine();
    let id = e.create().id;
    e.set_pick(&id, pick("high"));
    let a = e.save_preset(Some(&id)).unwrap();
    e.set_pick(&id, pick("low"));
    let b = e.save_preset(Some(&id)).unwrap();
    e.edit_preset(&a, "A".into(), "when\nit \"matters\"".into());
    e.edit_preset(&b, "A".into(), String::new());
    e.edit_preset(&b, "  ".into(), String::new());
    assert_eq!(names(&e), ["A".to_string(), b.clone()]);

    let (at, gone) = e.remove_preset("A").unwrap();
    e.edit_preset(&b, "A".into(), String::new());
    e.put_preset(at, gone);
    assert_eq!(names(&e), ["A 2", "A"]);

    let said = for_agents(&e.config(), true);
    assert!(said.contains("\"A 2\": demo"), "{said}");
    assert!(
        said.contains("When to use it: when it 'matters'\n"),
        "{said}"
    );

    e.set_config(|c| c.presets[0].connector = "gone".into());
    assert_eq!(usable(&e.config()).count(), 1);
    e.apply_preset(Some(&id), "A 2");
    assert_eq!(meta(&e, &id).pick, Some(pick("low")));
}

/// A run of the command line chooses for the conversation it makes, never for new ones, a
/// person's and an agent's from its shell alike: the model named on the line keeps a preset's
/// effort and speed on the preset's connector where that model takes them (not the preset
/// model's speed on one that does not take it), with the preset's mode; the model alone, without
/// a preset.
#[test]
fn the_command_line_chooses_for_its_conversation_alone() {
    let (rt, _dir, e) = engine();
    let from = e.create().id;
    let fast = Pick {
        speed: Some(alpaa_core::FAST.into()),
        ..pick("high")
    };
    e.set_pick(&from, fast.clone());
    e.set_mode(&from, Some(Mode::Plan));
    let name = e.save_preset(Some(&from)).unwrap();
    e.set_pick(&from, pick("low"));
    // Freer than the preset: only a person's direct launch keeps the preset's Plan mode.
    e.set_mode(&from, Some(Mode::Auto));
    let line = |model: &str| Pick {
        model: model.into(),
        effort: None,
        ..pick("low")
    };
    let high = Pick {
        effort: Some("high".into()),
        ..line(demo::LIMITED)
    };

    for (on, kept) in [(line(demo::MODEL), fast), (line(demo::LIMITED), high)] {
        let person = e.create().id;
        e.cli_pick(&person, Some(&name), Some(on.clone()));
        let child = e.cli_child(&from, "x", Vec::new(), Some(on), Some(name.clone()));
        let agents = rt.block_on(child).unwrap().id;
        for (id, mode) in [(person, Mode::Full), (agents, Mode::Full)] {
            let m = meta(&e, &id);
            assert_eq!((m.pick, m.mode), (Some(kept.clone()), Some(mode)));
        }
    }
    let alone = e.create().id;
    e.cli_pick(&alone, None, Some(line(demo::LIMITED)));
    assert_eq!(meta(&e, &alone).pick, Some(line(demo::LIMITED)));
    assert_eq!(e.config().default_pick, Some(pick("low")));
}

/// In the settings file: none written without a preset; a key a newer version wrote in one, and
/// a mode this version does not know, are kept as written; one without its model is left out
/// while the others still read.
#[test]
fn presets_go_round_the_settings_file() {
    let none = String::from_utf8(Config::default().to_bytes().unwrap()).unwrap();
    assert!(!none.contains("preset"), "{none}");
    let text = r#"
[[preset]]
name = "Review"
connector = "codex"
model = "gpt-5.5"
effort = "high"
mode = "plan"
when = "a diff"
color = "teal"

[[preset]]
name = "Newer"
connector = "codex"
model = "gpt-5.5"
mode = "review"

[[preset]]
name = "Broken"
"#;
    let c = Config::parse(text).unwrap();
    assert_eq!(c.presets.len(), 2);
    let p = &c.presets[0];
    assert_eq!((p.mode, p.when.as_str()), (Some(Mode::Plan), "a diff"));
    assert_eq!(c.presets[1].mode, None);
    let written = String::from_utf8(c.to_bytes().unwrap()).unwrap();
    assert_eq!(Config::parse(&written).unwrap().presets, c.presets);
    assert!(written.contains("color = \"teal\""), "{written}");
    assert!(written.contains("mode = \"review\""), "{written}");
}

#[test]
fn both_languages_carry_the_same_placeholders() {
    fn holes(s: &str) -> Vec<&str> {
        s.split('{')
            .skip(1)
            .filter_map(|r| r.split('}').next())
            .collect()
    }
    for (name, fr, en) in super::WORDS {
        assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
