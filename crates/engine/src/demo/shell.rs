//! The `shell-kept` scenario: a command the user ran with `!` whose output was longer than its
//! message keeps (`bang`): its head and its tail under its line, then where the whole of it is
//! kept in the files' store. Nothing runs: the message is seeded as the engine logs it.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::bang::prompt::{Ended, report};

pub(super) fn shell_kept(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Publier le site".into());
    // Allocated: the scenario's output, its message and its kept name, once when it is seeded.
    let whole = "PASS src/a.test.js\n".repeat(3_000) + "Tests: 3000 passed, 3000 total\n";
    let Ok(hex) = engine.inner.files.put(whole.as_bytes()) else {
        return;
    };
    let kept = engine.inner.files.link(&hex, Some("txt"));
    let output = alpaa_memory::text::clip_output(&whole);
    let said = report(
        std::path::Path::new("/work/site"),
        "npm test",
        Ended::Code(0),
        &output,
        Some((&kept, 0)),
    );
    // And a log past the kept file's ceiling: its start and its end kept, 205 MB of its middle out.
    let long = report(
        std::path::Path::new("/work/site"),
        "npm run build -- --verbose",
        Ended::Code(0),
        &output,
        Some((&kept, 214_958_080)),
    );
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Lance les tests avant de publier."),
            NewMsg::new(Kind::Work, &said),
            NewMsg::new(Kind::User, "Et le build, en verbeux."),
            NewMsg::new(Kind::Work, &long),
        ],
    );
}
