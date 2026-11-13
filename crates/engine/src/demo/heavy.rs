//! What turns left heavy in a repository, for the screenshots of the git panel: a conversation
//! whose agent packed its evidence into the repository's cache folder, so the row that names it
//! says which conversation left it. The repository itself is the capture's folder (`-Folder`).

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

pub(super) fn heavy(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Preuves de la synchro".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Garde les traces du bug de synchro, on les regardera demain.",
            ),
            NewMsg::new(
                Kind::Tool,
                r#"Bash {"command":"tar czf .cache/evidence-1108.tar.gz traces/"}"#,
            ),
            NewMsg::new(
                Kind::Echo,
                "traces/sync-0412.log
traces/sync-0413.log",
            ),
            NewMsg::new(
                Kind::Agent,
                "Les traces sont dans `.cache/evidence-1108.tar.gz`.",
            ),
        ],
    );
}
