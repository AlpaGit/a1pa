//! The agent's questions waiting in the conversation shown, for the captures of their block
//! (`decisions`): two cards (one the agent waits on, one that takes several choices), one
//! answered on its own and a secret answered in the user's words (hidden), (`decisions-auto`:
//! the Auto mode on, every question taken), and the chip of the next step.

use alpaa_core::{Answer, Choice, Question};

use crate::Engine;
use crate::questions::{Asked, Set, Taken};

fn choice(label: &str, detail: &str, recommended: bool) -> Choice {
    Choice {
        label: label.into(),
        detail: detail.into(),
        recommended,
    }
}

/// Seeds conversation `id`'s questions for `scenario`.
pub(super) fn seed(engine: &Engine, id: &str, scenario: &str) {
    let auto = scenario == "decisions-auto";
    let publish = Question {
        head: String::new(),
        text: "Publier la version 2.4 maintenant ?".into(),
        context: "Les tests passent et la note de version est prête ; la publication part chez les 3 200 utilisateurs.".into(),
        choices: vec![
            choice("Publier maintenant", "La version part tout de suite.", true),
            choice("Attendre demain", "Après la revue de l'équipe.", false),
        ],
        multi: false,
        blocks: true,
        secret: false,
        closed: false,
    };
    let checks = Question {
        head: "Contrôles".into(),
        text: "Quels contrôles ajouter à la CI ?".into(),
        context: String::new(),
        choices: vec![
            choice("fmt", "", true),
            choice("clippy", "", true),
            choice("tests lents", "Dix minutes de plus par build.", false),
        ],
        multi: true,
        blocks: false,
        secret: false,
        closed: false,
    };
    let name = Question {
        head: String::new(),
        text: "Garder l'ancien nom du module en alias ?".into(),
        context: String::new(),
        choices: vec![
            choice("Le garder un an", "", true),
            choice("Le retirer", "", false),
        ],
        multi: false,
        blocks: false,
        secret: false,
        closed: false,
    };
    // A CLI's secret, answered in the user's own words: hidden on screen.
    let token = Question {
        head: String::new(),
        text: "Jeton du registre ?".into(),
        context: String::new(),
        choices: Vec::new(),
        multi: false,
        blocks: true,
        secret: true,
        closed: false,
    };
    let taken = |q: &Question| {
        Some(Taken {
            answer: Answer::Picked(q.recommended()),
            auto: true,
            told: true,
        })
    };
    let asked = |q: Question, answer: Option<Taken>| Asked {
        question: q,
        answer,
        was: None,
    };
    let sets = vec![
        Set {
            n: 1,
            cli: false,
            from_cli: false,
            questions: vec![
                asked(name.clone(), taken(&name)),
                asked(
                    token,
                    Some(Taken {
                        answer: Answer::Own("npm_demo".into()),
                        auto: false,
                        told: true,
                    }),
                ),
            ],
            next: None,
            from: None,
        },
        Set {
            n: 2,
            cli: false,
            from_cli: false,
            questions: vec![
                asked(publish.clone(), auto.then(|| taken(&publish)).flatten()),
                asked(checks.clone(), auto.then(|| taken(&checks)).flatten()),
            ],
            next: Some("lancer les tests d'intégration".into()),
            from: None,
        },
    ];
    engine.inner.convs.lock().update(id, |m| {
        m.questions = sets;
        m.auto_answers = auto.then_some(true);
    });
    engine.inner.emit_conversations();
    if scenario == "decisions-writing" {
        engine.inner.emit(crate::EngineEvent::Turn {
            // Owned: the queued event outlives this borrowed conversation id.
            id: id.into(),
            state: crate::TurnState::Running,
            began: None,
        });
    }
}
