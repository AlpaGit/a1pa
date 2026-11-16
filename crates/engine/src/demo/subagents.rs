//! A CLI's own subagents, for the screenshots (`cli_agents`, `subchats::track::agents`): a turn
//! of a coding conversation that started two of its CLI's subagents, one done, the other still at
//! work, each with its thread: Claude Code's (the second in the background, its background work
//! tied to it, which stops it), or Codex's (`subagents-codex`: no kind, never in the background;
//! the first named by its path, with no task told, the second titled by its long task, as a
//! model whose multi-agent is `v1` starts one).

use std::sync::Arc;

use alpaa_core::{BoxFuture, Job, JobControl, JobKind, Kind, Subagent};
use alpaa_memory::NewMsg;

use crate::Engine;

/// The background work of the subagent at work: a stop said, nothing more (a screenshot).
struct Demo;

impl JobControl for Demo {
    fn stop(&self, _id: &str) {}

    fn output(&self, _id: &str) -> BoxFuture<'static, Option<String>> {
        Box::pin(async { None })
    }
}

pub(super) fn subagents(engine: &Engine, cli: &'static str) {
    let codex = cli == "Codex";
    let folder = engine.paths().data.join("demo-app");
    let _ = std::fs::create_dir_all(&folder);
    let meta = engine.create();
    let id = meta.id.as_str();
    context(engine, id);
    engine.rename(id, "Parseur et fichiers vides".into());
    engine.add_folder(id, folder);
    // Dated a minute before the subagents (the seed logs them later, on the engine's runtime):
    // the track shows the turn's subagents.
    let before = crate::conversations::now_ms() - 60_000;
    let dated = |kind, text: &str| {
        let mut m = NewMsg::new(kind, text);
        m.date = Some(before);
        m
    };
    engine.seed(
        id,
        vec![
            dated(
                Kind::User,
                "Trouve pourquoi le parseur échoue sur un fichier vide, et lance les tests en parallèle.",
            ),
            dated(
                Kind::Agent,
                match codex {
                    true => "Un sous-agent a trouvé la cause dans `src/parse.rs` ; un autre fait tourner les tests, je te dis ce qu'ils donnent.",
                    false => "Un sous-agent a trouvé la cause dans `src/parse.rs` ; un autre fait tourner les tests en arrière-plan, je te dis ce qu'ils donnent.",
                },
            ),
        ],
    );
    let told = |s| engine.inner.cli_agent_told(id, s);
    let entry = |call: &str, kind, text: &str| Subagent::Entry {
        call: call.into(),
        kind,
        text: text.into(),
    };
    // Owned: the told event owns its words.
    let said = |claude: &str| match codex {
        true => String::new(),
        false => claude.to_string(),
    };
    told(Subagent::Started {
        call: "toolu_demo_find".into(),
        what: "Trouver la cause".into(),
        kind: said("Explore"),
        task: said("Trouve où `src/parse.rs` échoue quand le fichier est vide. Ne modifie rien."),
        parent: None,
        background: false,
        cli,
    });
    for (kind, text) in [
        (Kind::Tool, r#"Grep {"pattern":"fn parse_header"}"#),
        (
            Kind::Echo,
            "src/parse.rs:41: pub fn parse_header(input: &str) -> Header {",
        ),
        (
            Kind::Tool,
            r#"Read {"file_path":"src/parse.rs","offset":41,"limit":20}"#,
        ),
        (
            Kind::Echo,
            "41  pub fn parse_header(input: &str) -> Header {\n42      let first = input.lines().next().unwrap();",
        ),
        (
            Kind::Agent,
            "La cause est ligne 42 : `parse_header` prend la première ligne avec `unwrap()`, qui \
             panique sur un fichier vide.\n\nUn `let Some(first) = ... else { return Header::default() }` \
             suffit ; aucun test ne couvre ce cas.",
        ),
    ] {
        told(entry("toolu_demo_find", kind, text));
    }
    if !codex {
        told(Subagent::Usage {
            call: "toolu_demo_find".into(),
            model: "Claude Sonnet".into(),
            usage: alpaa_core::Usage {
                input: 1200,
                cache_read: 520_000,
                cache_write: 800,
                output: 640,
                ..Default::default()
            },

            request: true,
            completed: true,
        });
        told(Subagent::Usage {
            call: "toolu_demo_find".into(),
            model: "Claude Sonnet".into(),
            usage: alpaa_core::Usage {
                input: 1000,
                cache_read: 521_800,
                cache_write: 0,
                output: 920,
                ..Default::default()
            },

            request: true,
            completed: true,
        });
    }
    told(Subagent::Ended {
        call: "toolu_demo_find".into(),
        ok: true,
    });
    // Codex titles it by its task's first sentence, whole.
    let (what, task) = match codex {
        true => (
            "Lance cargo test dans tout le dossier demo-app et dis-moi quels tests échouent, et pourquoi",
            "Lance cargo test dans tout le dossier demo-app et dis-moi quels tests échouent, et pourquoi. Ne modifie rien.",
        ),
        false => (
            "Lancer les tests",
            "Lance `cargo test` et dis-moi ce qui échoue.",
        ),
    };
    told(Subagent::Started {
        call: "toolu_demo_tests".into(),
        what: what.into(),
        kind: said("general-purpose"),
        task: task.into(),
        parent: None,
        background: !codex,
        cli,
    });
    for (kind, text) in [
        (Kind::Agent, "Je lance toute la suite."),
        (Kind::Tool, r#"Bash {"command":"cargo test"}"#),
        (Kind::Echo, "running 42 tests"),
    ] {
        told(entry("toolu_demo_tests", kind, text));
    }
    if codex {
        return;
    }
    let job = Job {
        id: "t_demo_tests".into(),
        kind: JobKind::Agent,
        what: "Lancer les tests".into(),
        since: crate::conversations::now_ms(),
        agent: Some("toolu_demo_tests".into()),
    };
    let control: Arc<dyn JobControl> = Arc::new(Demo);
    engine.inner.jobs_told(id, 900_101, vec![job], control);
}

/// A large cached context and a smaller last request, with the whole traffic visible beside it.
fn context(engine: &Engine, id: &str) {
    use crate::context::{Call, Part, Spread};
    use alpaa_core::{Traffic, Usage};
    let first = Usage {
        input: 1000,
        cache_read: 520_000,
        cache_write: 2000,
        output: 1800,
        ..Default::default()
    };
    let last = Usage {
        input: 1000,
        cache_read: 178_000,
        cache_write: 1000,
        output: 1200,
        ..Default::default()
    };
    let mut spread = Spread::of(Call::Turn, 1_000_000);
    spread.add(Part::System, 8000);
    spread.add(Part::Messages, 60_000);
    // Owned: the same instruction-file row as a real measured call.
    spread.with_instructions(vec![crate::context::Instruction {
        path: engine.paths().data.join("demo-app/AGENTS.md"),
        bytes: 1_000_000,
        tokens: 303_031,
    }]);
    spread.rated(Default::default());
    spread.count(&first, &last, true);
    if let Some(c) = spread.counted.as_mut() {
        c.reported_only = true;
        c.traffic = Some(Box::new(Traffic {
            requests: 14,
            first: first.prefix(),
            last: last.prefix(),
            peak: 531_000,
            incomplete: 0,
            usage: Usage {
                input: 14_000,
                cache_read: 6_642_000,
                cache_write: 44_000,
                output: 25_000,
                ..Default::default()
            },
        }));
    }
    engine.inner.emit(crate::EngineEvent::Context {
        // Owned: the demo emits the same event as a measured turn.
        id: id.to_string(),
        spread,
    });
}
