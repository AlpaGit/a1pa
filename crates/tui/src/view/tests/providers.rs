//! The providers' dialog: the ones set up first, the others under their groups, the action of
//! the highlighted row run by Enter.

use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{draw, has, in_lang, key, row_of, show};
use crate::app::Overlay;
use crate::app::tests::app;

#[test]
fn the_providers_set_up_come_first_and_enter_runs_a_rows_action() {
    for (l, title, add, agents) in [
        (Lang::En, "Providers", "Add a provider", "Coding agents"),
        (
            Lang::Fr,
            "Fournisseurs",
            "Ajouter un fournisseur",
            "Agents de code",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.overlay = Some(Overlay::Providers(crate::app::Providers::default()));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} providers"), &lines);
                let head = row_of(&lines, title).expect("its title");
                let anthropic = row_of(&lines, "Anthropic").expect("Anthropic, set up");
                let openai = row_of(&lines, "OpenAI").expect("OpenAI, set up");
                let more = row_of(&lines, add).expect("the others' title");
                assert!(head < anthropic && anthropic < openai && openai < more);
                // The account's state and its window, beside the provider's name.
                assert!(lines[anthropic].contains("42 %"), "{}", lines[anthropic]);
            }
            // Down to the first agent, under its group: Enter adds it.
            let rows = a.provider_rows();
            let gemini = rows
                .iter()
                .position(|r| r.id == alpaa_engine::providers::ProviderId::Agent("gemini"))
                .expect("Gemini CLI's row");
            for _ in 0..gemini {
                a.input(key(KeyCode::Down));
            }
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(has(&lines, agents), "the list scrolled to its group");
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("add gemini"), 1);
        });
    }
}

/// Antigravity's program missing: its row offers to install it, and Enter asks the host to
/// fetch it; while it comes, its row says how much came.
#[test]
fn an_agent_a1pa_fetches_is_installed_from_its_row() {
    use alpaa_engine::config::{AgentSettings, ConnectorKind};
    use alpaa_engine::servers::Listing;
    for (l, install, fetching) in [
        (Lang::En, "Install", "Downloading the agent… 42%"),
        (Lang::Fr, "Installer", "Téléchargement de l'agent… 42 %"),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut g = crate::app::tests::connector(
                "antigravity",
                ConnectorKind::Agent,
                "Antigravity",
                None,
            );
            g.config.agent = Some(AgentSettings {
                preset: Some("antigravity".into()),
                command: "agy".into(),
                ..Default::default()
            });
            g.listing = Some(Listing::Missing);
            a.connectors.push(g);
            a.overlay = Some(Overlay::Providers(crate::app::Providers::default()));
            let rows = a.provider_rows();
            let at = rows
                .iter()
                .position(|r| r.id == alpaa_engine::providers::ProviderId::Agent("antigravity"))
                .expect("Antigravity's row");
            for _ in 0..at {
                a.input(key(KeyCode::Down));
            }
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} agent install"), &lines);
                let row = row_of(&lines, "Antigravity").expect("its row");
                assert!(lines[row].contains(install), "{}", lines[row]);
            }
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("install agent antigravity"), 1);
            if let Some(c) = a.connectors.last_mut() {
                c.listing = Some(Listing::Fetching(Some(42)));
            }
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 agent fetching"), &lines);
            assert!(has(&lines, fetching), "how much came");
        });
    }
}

/// The highlighted provider's account: its program looked at once Ctrl+D asks it, and what
/// a1pa sees of it (where it is, what it answered, the PATH) at the dialog's foot, the rows
/// above it staying where they are; the program not found said so.
#[test]
fn the_highlighted_provider_shows_what_a1pa_sees_of_its_program() {
    use alpaa_engine::providers::seen::{Answer, Seen};
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.run(crate::app::Action::Providers);
        assert_eq!(a.port.count("program_seen claude"), 0, "only when asked");
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "Ctrl+D : diagnostic du programme"));
        a.input(super::ctrl('d'));
        assert_eq!(a.port.count("program_seen claude"), 1);
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "Lecture du programme"));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Up));
        assert_eq!(a.port.count("program_seen claude"), 1, "once per opening");
        a.programs.insert(
            "claude".into(),
            Some(Seen {
                program: "claude".into(),
                at: Some("C:/outils/claude.exe".into()),
                tried: None,
                script: None,
                runs: None,
                answer: Some(Answer::Said("bonjour".into())),
                path: vec!["C:/outils".into(), "C:/Windows".into()],
            }),
        );
        let (lines, _) = draw(&mut a, 120, 40);
        show("Fr 120x40 providers, a program seen", &lines);
        let anthropic = row_of(&lines, "Anthropic").expect("its row");
        let program = row_of(&lines, "Programme : C:/outils/claude.exe").expect("its place");
        assert!(program > anthropic, "at the foot");
        assert!(has(&lines, "Réponse de claude à --version : bonjour"));
        assert!(has(&lines, "PATH vu par a1pa : C:/outils"));
        a.programs.insert(
            "claude".into(),
            Some(Seen {
                program: "claude".into(),
                at: None,
                tried: None,
                script: None,
                runs: None,
                answer: None,
                path: Vec::new(),
            }),
        );
        let (lines, _) = draw(&mut a, 80, 24);
        show("Fr 80x24 providers, a program not found", &lines);
        assert!(has(&lines, "claude, introuvable dans le PATH"));
        assert!(has(&lines, "PATH vu par a1pa : vide"));
        // The rows keep their place as the foot changes.
        let before = row_of(&lines, "Anthropic");
        a.input(key(KeyCode::Down));
        let (lines, _) = draw(&mut a, 80, 24);
        assert_eq!(row_of(&lines, "Anthropic"), before);
    });
}

/// An already set-up Google account row lets a terminal user add a second Google account on Enter.
#[test]
fn a_set_up_google_account_can_add_another_account() {
    use alpaa_engine::config::ConnectorKind;
    for (l, label) in [
        (Lang::En, "Add an account"),
        (Lang::Fr, "Ajouter un compte"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.connectors.push(crate::app::tests::connector(
                "google",
                ConnectorKind::GoogleAccount,
                "Google",
                None,
            ));
            a.overlay = Some(Overlay::Providers(crate::app::Providers::default()));
            let rows = a.provider_rows();
            let google = rows
                .iter()
                .position(|r| r.id == alpaa_engine::providers::ProviderId::Google)
                .expect("Google's row");
            for _ in 0..google {
                a.input(key(KeyCode::Down));
            }
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} google add account"), &lines);
                let row = row_of(&lines, "Google").expect("Google's row");
                assert!(lines[row].contains(label), "{}", lines[row]);
            }
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("add account GoogleAccount"), 1);
            assert!(a.overlay.is_none(), "dialog closes on add");
        });
    }
}
