//! A coding agent of the user's own in the terminal (docs/CONNECTORS.md §1.4): added from the
//! palette by its preset, its row in the picker while it is read or once it does not answer, its
//! profiles and its own settings from the palette.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use alpaa_engine::servers::Listing;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, connector, type_text};

#[test]
fn an_agent_is_added_from_the_palette() {
    for (l, find, entry) in [
        (Lang::En, "agent gemini", "Add an agent: Gemini CLI"),
        (Lang::Fr, "agent gemini", "Ajouter un agent : Gemini CLI"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, find);
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} agent palette"), &lines);
                assert!(has(&lines, entry));
            }
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("add gemini  "), "added from its preset");
        });
    }
}

/// The models' names in the picker: an agent's as it gave them, the user's own over a built-in
/// one, and a model the user added.
#[test]
fn the_picker_says_the_models_by_their_names() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let mut k = connector("kiro", ConnectorKind::Agent, "Kiro", None);
        k.config.agent = Some(alpaa_engine::config::AgentSettings {
            command: "kiro-cli".into(),
            models: vec![alpaa_engine::config::AgentModelSettings {
                id: "claude-sonnet-4.5".into(),
                name: Some("Claude Sonnet 4.5".into()),
                efforts: vec!["low".into(), "high".into()],
            }],
            ..Default::default()
        });
        let mut c = connector("perso", ConnectorKind::AnthropicAccount, "Perso", None);
        c.config.own_models = Some(alpaa_engine::config::OwnModels {
            added: vec!["claude-opus-5-5[1m]".into()],
            names: [("sonnet".to_string(), "Sonnet du quotidien".to_string())].into(),
        });
        a.connectors.insert(0, c);
        a.connectors.insert(0, k);
        a.input(ctrl('p'));
        // The model's panel, then its list.
        a.input(key(KeyCode::Enter));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("Fr {w}x{h} picker names"), &lines);
            assert!(has(&lines, "Claude Sonnet 4.5"), "the agent's own name");
            assert!(has(&lines, "Sonnet du quotidien"), "the user's name first");
            assert!(has(&lines, "Opus 5.5 1M"), "a model added by hand");
        }
    });
}

#[test]
fn an_agents_row_says_it_is_read_or_why_not() {
    for (l, failed) in [
        (Lang::En, "Not installed on this computer"),
        (Lang::Fr, "Pas installé sur cet ordinateur"),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut g = connector("gemini", ConnectorKind::Agent, "Gemini CLI", None);
            g.listing = Some(Listing::Missing);
            a.connectors.push(g);
            a.input(ctrl('p'));
            // The model's panel, then its list.
            a.input(key(KeyCode::Enter));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} agent failed"), &lines);
                assert!(has(&lines, "Gemini CLI"));
                assert!(has(&lines, failed), "why, in the interface's language");
            }
        });
    }
}

/// An agent's profiles in the palette, by their names, in the interface's language.
#[test]
fn the_palette_says_the_agents_profiles() {
    for (l, entry) in [
        (Lang::En, "Agent profile: Spec"),
        (Lang::Fr, "Profil de l'agent : Spec"),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut k = connector("kiro", ConnectorKind::Agent, "Kiro", None);
            let p = |id: &str, name: &str| alpaa_engine::config::AgentProfileSettings {
                id: id.into(),
                name: Some(name.into()),
                about: None,
            };
            k.config.agent = Some(alpaa_engine::config::AgentSettings {
                command: "kiro-cli".into(),
                profiles: vec![p("kiro_default", "Default"), p("kiro_spec", "Spec")],
                profile: Some("kiro_default".into()),
                ..Default::default()
            });
            a.connectors.push(k);
            a.list[0].pick = Some(crate::app::tests::pick("kiro", "default"));
            // The profile in force on the composer's card, beside the model: the agent's default.
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 profile card"), &lines);
            assert!(lines.iter().any(|l| l.contains("Default")), "the card");
            a.input(ctrl('k'));
            type_text(&mut a, "spec");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} profile palette"), &lines);
                assert!(has(&lines, entry));
            }
        });
    }
}

/// An agent's own settings from the palette: its command line and its variables, a name alone
/// for the one whose value only the computer has; Enter sends what the lines say, the value kept
/// where none was typed.
#[test]
fn an_agents_settings_are_edited_from_the_palette() {
    for (l, find, title, folder) in [
        (
            Lang::En,
            "connector settings kiro",
            "Connector settings: Kiro",
            "Folder",
        ),
        (
            Lang::Fr,
            "reglages du connecteur kiro",
            "Réglages du connecteur : Kiro",
            "Dossier",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut k = connector("kiro", ConnectorKind::Agent, "Kiro", None);
            k.config.agent = Some(alpaa_engine::config::AgentSettings {
                command: "kiro-cli".into(),
                args: vec!["acp".into()],
                // A client is sent the name, never the value.
                env: [("KIRO_API_KEY".to_string(), String::new())].into(),
                sensitive: vec!["KIRO_API_KEY".into()],
                ..Default::default()
            });
            a.connectors.push(k);
            a.input(ctrl('k'));
            type_text(&mut a, find);
            a.input(key(KeyCode::Enter));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} instance"), &lines);
                assert!(has(&lines, title));
                assert!(has(&lines, "kiro-cli acp"));
                assert!(has(&lines, "KIRO_API_KEY"));
            }
            // The variables' line, then a proxy pasted after the key's name: it stays in the
            // dialog's line, never in the conversation's draft.
            a.input(key(KeyCode::Tab));
            a.input(crossterm::event::Event::Paste(
                " HTTPS_PROXY=http://p:3128".into(),
            ));
            assert!(matches!(a.overlay, Some(crate::app::Overlay::Instance(_))));
            assert!(
                !a.port
                    .calls
                    .borrow()
                    .iter()
                    .any(|c| c.contains("HTTPS_PROXY"))
            );
            a.input(key(KeyCode::Enter));
            let calls = a.port.calls.borrow();
            let sent = calls
                .iter()
                .find(|c| c.starts_with("instance kiro"))
                .expect("saved");
            assert!(
                sent.contains(r#"("KIRO_API_KEY", None)"#),
                "the key kept: {sent}"
            );
            assert!(sent.contains(r#"("HTTPS_PROXY", Some("http://p:3128"))"#));
            assert!(
                sent.contains(r#"sensitive: ["KIRO_API_KEY", "HTTPS_PROXY"]"#),
                "a variable added is hidden first"
            );
            drop(calls);
            // An account: its program, folder and arguments too.
            a.input(ctrl('k'));
            type_text(&mut a, &find.replace("kiro", "perso"));
            a.input(key(KeyCode::Enter));
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 instance account"), &lines);
            assert!(has(&lines, folder));
        });
    }
}

/// The ACP registry from the palette: read on that gesture, its agents listed and filtered by
/// what is typed, Enter adds the one highlighted.
#[test]
fn the_registry_lists_its_agents_and_adds_one() {
    use alpaa_engine::agents::registry::{Listed, Start};
    for (l, find, title) in [
        (Lang::En, "acp registry", "Agents of the ACP registry"),
        (Lang::Fr, "registre acp", "Agents du registre ACP"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, find);
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("registry"), "read on the gesture");
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 registry reading"), &lines);
            assert!(has(&lines, title));
            let agent = |id: &str, name: &str, about: &str| Listed {
                id: id.into(),
                name: name.into(),
                version: "1.0.0".into(),
                about: Some(about.into()),
                start: Start::Package {
                    tool: "npx".into(),
                    package: id.into(),
                    args: Vec::new(),
                    env: Vec::new(),
                },
            };
            a.handle(crate::port::Msg::Registry(Ok(vec![
                agent("amp-acp", "Amp", "ACP wrapper for the Amp coding agent"),
                agent("cline", "Cline", "Autonomous coding agent in your terminal"),
                agent("fast-agent", "fast-agent", "Build and run agents in Python"),
            ])));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} registry"), &lines);
                assert!(has(&lines, "Cline"));
            }
            type_text(&mut a, "python");
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("add registry fast-agent"));
        });
    }
}
