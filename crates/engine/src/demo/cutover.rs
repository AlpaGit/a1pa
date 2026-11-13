//! In production or in development, for the screenshots: `cutover`, a conversation whose
//! project is in development; `cutover-feature`, one whose feature is not yet in production in a
//! project that is.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::projects::ProjectState;

pub(super) fn cutover(engine: &Engine, feature: bool) {
    let folder = std::path::PathBuf::from(match cfg!(windows) {
        true => "D:\\work\\boutique",
        false => "/home/demo/work/boutique",
    });
    // Cloned: the conversation keeps its folder, the project's state is set by it.
    let meta = engine.create_in(vec![folder.clone()]);
    engine.rename(&meta.id, "Nouveau tunnel de paiement".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Remplace l'ancien format des paniers par le nouveau, partout.",
            ),
            NewMsg::new(
                Kind::Agent,
                "C'est fait en hardcutover : l'ancien format et sa lecture sont retirés, les \
                 paniers de test sont refaits.",
            ),
        ],
    );
    match feature {
        true => engine.set_unreleased(&meta.id, true),
        false => engine.set_project(
            &folder,
            ProjectState {
                dev: true,
                ..ProjectState::default()
            },
        ),
    }
}
