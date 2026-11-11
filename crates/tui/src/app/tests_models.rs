//! Alt+. and Alt+, go to the next and previous model of the conversation's connector (Alt+; as
//! Alt+. on a French keyboard); Alt+F goes round the speeds the model declares, and nowhere for
//! a model that runs at one. The model's panel (Ctrl+P): Left and Right step the effort among the
//! model's real levels, F the speed, R back to the defaults, Enter opens the list, Escape there
//! comes back to the panel.

use alpaa_core::Pick;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::tests::{app, pick};
use crate::port::Port;

fn alt(c: char) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT))
}

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn alt_period_and_comma_step_through_the_connectors_models() {
    let mut app = app();
    app.list[0].pick = Some(pick("openai", "gpt-6.1-sol"));
    app.input(alt('.'));
    assert!(app.port.took("pick a openai/gpt-6-astra"));
    app.input(alt(','));
    assert!(
        app.port.took("pick a openai/gpt-6-luna"),
        "round from the first to the last"
    );
    app.input(alt(';'));
    assert_eq!(app.port.count("pick a openai/gpt-6-astra"), 2);
}

/// In the picker, Alt and a key of the digit row pick the connector's N-th model, the
/// characters a French keyboard types there too.
#[test]
fn alt_and_the_digit_rows_key_pick_in_the_picker() {
    let mut app = app();
    app.list[0].pick = Some(pick("openai", "gpt-6-luna"));
    app.input(Event::Key(KeyEvent::new(
        KeyCode::Char('p'),
        KeyModifiers::CONTROL,
    )));
    app.input(key(KeyCode::Enter));
    assert_eq!(
        app.port.count("models touched openai"),
        1,
        "the panel opened on its connector, then the list from it"
    );
    app.input(alt('é'));
    assert!(app.port.took("pick a openai/gpt-6-astra"));
    assert!(app.overlay.is_none());
}

#[test]
fn alt_f_goes_round_the_speeds_the_model_declares() {
    let mut app = app();
    app.list[0].pick = Some(pick("openai", "gpt-6-astra"));
    app.input(alt('f'));
    assert!(app.port.took("pick a openai/gpt-6-astra @fast"));
    app.list[0].pick = Some(Pick {
        speed: Some("fast".into()),
        ..pick("openai", "gpt-6-astra")
    });
    app.input(alt('f'));
    assert!(app.port.took("pick a openai/gpt-6-astra @ultrafast"));
    app.list[0].pick = Some(pick("claude", "sonnet"));
    let before = app.port.count("pick ");
    app.input(alt('f'));
    assert_eq!(
        app.port.count("pick "),
        before,
        "one speed: nothing to change"
    );
}

/// On the panel, the effort steps from the one in force (GPT-6 Astra's default level, medium,
/// when none is chosen) among its real levels; F changes the speed, R goes back to the defaults;
/// Enter opens the list and Escape there comes back to the panel.
#[test]
fn the_panel_steps_the_effort_and_the_speed() {
    use super::overlay::Overlay;
    let mut app = app();
    app.list[0].pick = Some(pick("openai", "gpt-6-astra"));
    app.input(Event::Key(KeyEvent::new(
        KeyCode::Char('p'),
        KeyModifiers::CONTROL,
    )));
    assert!(matches!(app.overlay, Some(Overlay::Panel)));
    app.input(key(KeyCode::Right));
    assert!(app.port.took("pick a openai/gpt-6-astra ~high"));
    app.input(key(KeyCode::Left));
    assert!(app.port.took("pick a openai/gpt-6-astra ~low"));
    app.input(key(KeyCode::Char('f')));
    assert!(app.port.took("pick a openai/gpt-6-astra @fast"));
    app.list[0].pick = Some(Pick {
        effort: Some("max".into()),
        speed: Some("fast".into()),
        ..pick("openai", "gpt-6-astra")
    });
    let before = app.port.count("pick ");
    app.input(key(KeyCode::Right));
    assert_eq!(app.port.count("pick "), before, "max is the top");
    app.input(key(KeyCode::Char('r')));
    assert!(
        app.port.took("pick a openai/gpt-6-astra"),
        "back to the defaults"
    );
    app.input(key(KeyCode::Enter));
    assert!(matches!(app.overlay, Some(Overlay::Picker(_))));
    app.input(key(KeyCode::Esc));
    assert!(matches!(app.overlay, Some(Overlay::Panel)));
    app.input(key(KeyCode::Esc));
    assert!(app.overlay.is_none());
}

/// An agent's profiles are in the palette once words are typed, but the one in force; Enter
/// sets the one chosen for the conversation shown.
#[test]
fn the_palette_offers_the_agents_profiles() {
    use alpaa_engine::config::{AgentProfileSettings, AgentSettings, ConnectorKind};
    let mut app = app();
    let mut kiro = super::tests::connector("kiro", ConnectorKind::Agent, "Kiro", None);
    let p = |id: &str, name: &str| AgentProfileSettings {
        id: id.into(),
        name: Some(name.into()),
        about: None,
    };
    kiro.config.agent = Some(AgentSettings {
        profiles: vec![p("kiro_default", "Default"), p("spec", "Spec")],
        profile: Some("kiro_default".into()),
        ..AgentSettings::default()
    });
    app.connectors.push(kiro);
    app.list[0].pick = Some(pick("kiro", "default"));
    app.input(super::tests::ctrl('k'));
    super::tests::type_text(&mut app, "spec");
    app.input(key(KeyCode::Enter));
    assert!(app.port.took("profile a Some(\"spec\")"));
    app.list[0].profile = Some(("kiro".into(), "spec".into()));
    app.input(super::tests::ctrl('k'));
    super::tests::type_text(&mut app, "profil");
    let entries = app.model_entries();
    assert!(
        entries
            .iter()
            .any(|e| matches!(e, super::overlay::Entry::Profile(id, _) if id == "kiro_default")),
        "the default offered back"
    );
    assert!(
        !entries
            .iter()
            .any(|e| matches!(e, super::overlay::Entry::Profile(id, _) if id == "spec")),
        "the one in force is not offered"
    );
}

/// The user's presets head the picker: the highlight goes up to one, and Enter applies it to
/// the conversation, by its name.
#[test]
fn a_preset_heads_the_picker_and_enter_applies_it() {
    let mut app = app();
    app.list[0].pick = Some(pick("openai", "gpt-6-luna"));
    app.port
        .presets
        .borrow_mut()
        .push(alpaa_engine::presets::Preset {
            name: "Review".into(),
            connector: "openai".into(),
            model: "gpt-6.1-sol".into(),
            effort: None,
            speed: None,
            mode: None,
            when: "a diff".into(),
            more: Default::default(),
        });
    app.order = app.port.model_order();
    app.input(Event::Key(KeyEvent::new(
        KeyCode::Char('p'),
        KeyModifiers::CONTROL,
    )));
    app.input(key(KeyCode::Enter));
    for _ in 0..12 {
        app.input(key(KeyCode::Up));
    }
    app.input(key(KeyCode::Enter));
    assert!(
        app.port.took("preset Some(\"a\") Review"),
        "{:?}",
        app.port.calls.borrow()
    );
    assert!(app.overlay.is_none());
}
