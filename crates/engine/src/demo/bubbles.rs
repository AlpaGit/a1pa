//! Messages of the user's written in Markdown, for the screenshots of their bubbles: a short
//! one, one with marks, line breaks and a list, one with a code block (a long line) and a quote,
//! one as typed in a terminal (a path, shell variables, an indented trace), one that draws
//! nothing as Markdown, and a long one with a list from 2025 and a table (a reply has one too).

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

const MARKED: &str = "Peux-tu relire **ce plan** avant `cargo test` ?\nDeux points :\n\n\
1. garder la vue *telle quelle*\n2. ~~tout recompiler~~ seulement `engine`\n\nMerci !";

const BLOCK: &str = "Ce test échoue :\n\n```rust\n#[test]\nfn grows() {\n    assert_eq!(view.len(), 64, \"la vue doit garder ses 64 lignes après le dernier lot de fusion\");\n}\n```\n\n\
> attendu 64, reçu 63\n\nUne idée ? Voir https://example.com/issue/42";

const TYPED: &str = "Dans D:\\work\\.git\\hooks, `echo $HOME/$USER` affiche $HOME, et la trace :\n\
Error: view too short\n    at merge (view.rs:120)\n    at batch (view.rs:88)";

const LONG: &str = "Dernière question, plus longue : quand la vue passe de 128 à 64 Ko, les \
lignes les plus anciennes fusionnent par paires, et je voudrais savoir si l'ordre des lots change \
quelque chose au cache du fournisseur.\n\n2025. le premier lot\n2026. le second\n\n\
| Lot | Lignes |\n|---|---|\n| 1 | 64 |\n| 2 | 32 |";

pub(super) fn bubbles(engine: &Engine) {
    let meta = engine.create();
    // Owned: the title, once for the scenario.
    engine.rename(&meta.id, "Plan de relecture".into());
    engine.seed(
        &meta.id,
        // The scenario's messages, built once.
        vec![
            NewMsg::new(Kind::User, "Salut !"),
            NewMsg::new(Kind::Agent, "Bonjour, je t'écoute."),
            NewMsg::new(Kind::User, MARKED),
            NewMsg::new(
                Kind::Agent,
                "Le plan tient : la vue reste **telle quelle**, et seul `engine` se recompile.",
            ),
            NewMsg::new(Kind::User, BLOCK),
            NewMsg::new(
                Kind::Agent,
                "La vue perd une ligne au dernier lot : je regarde la fusion.",
            ),
            NewMsg::new(Kind::User, TYPED),
            NewMsg::new(Kind::User, "---"),
            NewMsg::new(Kind::Agent, "La trace montre la fusion, pas le lot."),
            NewMsg::new(Kind::User, LONG),
            NewMsg::new(
                Kind::Agent,
                "L'ordre des lots ne change rien au préfixe déjà lu :\n\n| Lot | Lu |\n|---|---|\n\
                 | 1 | oui |",
            ),
        ],
    );
}
