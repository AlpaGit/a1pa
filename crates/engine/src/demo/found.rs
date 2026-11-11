//! Long messages with a word deep inside, for the screenshots of a search that lands on the
//! word: "jalon" far down a message of the user's, "pivot" far down a reply.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

pub(super) fn found(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Notes de conception".into());
    // Built once for the scenario: two long texts, each with its word near its end.
    let mut asked = String::from("Voici mes notes, ligne par ligne :\n");
    for k in 1..=30 {
        let word = if k == 26 {
            "un jalon à tenir"
        } else {
            "une note"
        };
        asked.push_str(&format!("{k}. Ici, {word} sur le flux d'événements.\n"));
    }
    let mut reply = String::new();
    for k in 1..=40 {
        let word = if k == 33 {
            "le **pivot** de toute la conception"
        } else {
            "un détail de mise en œuvre"
        };
        reply.push_str(&format!(
            "Paragraphe {k} : ce point décrit {word}, avec assez de mots pour tenir une ligne \
             entière dans la colonne de lecture.\n\n"
        ));
    }
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, asked),
            NewMsg::new(Kind::Agent, reply),
            NewMsg::new(Kind::User, "Merci, c'est clair."),
            NewMsg::new(Kind::Agent, "Avec plaisir."),
        ],
    );
}
