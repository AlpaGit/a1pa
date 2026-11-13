//! A reply that names commands in inline code, for the screenshots of those a1pa knows drawn as
//! discreet links (`/modele`, `/effort high`, a template of the demo's folder) beside code that is
//! no command (`/usr/bin`, `cargo test`) and a command nobody knows (`/deploy`).

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

const REPLY: &str = "Pour ce refactor, passe sur un modèle plus fort avec `/modele` (ou `/effort high` si tu restes sur celui-ci), puis lance `/triage 12` : le modèle de prompt du projet lit l'issue et propose un plan.\n\nLes tests passent avec `cargo test`, et le binaire est sous `/usr/bin`. `/deploy` n'existe pas ici : il reste du code.";

/// The template the reply names, in the demo's own config folder.
const TEMPLATE: &str = "---\ndescription: Lit une issue et propose un plan\n---\nLis l'issue $1 et propose un plan en trois étapes.\n";

pub(super) fn commands(engine: &Engine) {
    let dir = engine.paths().config.parent().map(|p| p.join("commands"));
    if let Some(dir) = dir {
        let wrote = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join("triage.md"), TEMPLATE));
        if let Err(e) = wrote {
            tracing::warn!("the demo's template: {e}");
        }
    }
    let meta = engine.create();
    engine.rename(&meta.id, "Refactor du parseur".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Comment je m'y prends pour ce refactor ?"),
            NewMsg::new(Kind::Agent, REPLY),
        ],
    );
}
