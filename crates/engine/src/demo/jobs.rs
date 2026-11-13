//! Work a coding agent left running in the background, for the screenshots: a dev server and a
//! watch on the tests in one conversation (`jobs`), their outputs read from a demo control; a
//! second conversation with five jobs, counted in one line.

use std::sync::Arc;

use alpaa_core::{BoxFuture, Job, JobControl, JobKind, Kind};
use alpaa_memory::NewMsg;

use crate::Engine;

/// The demo's background work: its outputs as a dev server and a test watch write them, and a
/// stop that ends the job, as the CLI would tell it.
struct Demo {
    engine: std::sync::Weak<crate::Inner>,
    id: String,
    source: u64,
    jobs: parking_lot::Mutex<Vec<Job>>,
}

impl JobControl for Demo {
    fn stop(&self, id: &str) {
        let left: Vec<Job> = {
            let mut jobs = self.jobs.lock();
            jobs.retain(|j| j.id != id);
            // Cloned: the set told, a few short strings.
            jobs.clone()
        };
        if let Some(inner) = self.engine.upgrade() {
            let me: Arc<dyn JobControl> = Arc::new(Demo {
                engine: std::sync::Weak::clone(&self.engine),
                // Owned: the next control keeps what this one held.
                id: self.id.clone(),
                source: self.source,
                jobs: parking_lot::Mutex::new(left.clone()),
            });
            inner.jobs_told(&self.id, self.source, left, me);
        }
    }

    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>> {
        let out = match id {
            "dev" => {
                "> vite\n\n  VITE v6.4.1  ready in 412 ms\n\n  Local:   http://localhost:5173/\n  \
                 Network: use --host to expose\n\n12:04:31 [vite] page reload src/App.tsx\n\
                 12:06:02 [vite] hmr update /src/parse.ts"
            }
            "tests" => {
                " PASS  tests/parse.test.ts (2 tests)\n FAIL  tests/empty.test.ts\n  \
                 Expected: []\n  Received: undefined\n\nTests: 1 failed, 2 passed, 3 total\n\
                 Watching for file changes..."
            }
            _ => "",
        };
        // Owned: the answer outlives the borrow.
        let out = Some(out.to_string());
        Box::pin(async move { out })
    }
}

fn job(id: &str, kind: JobKind, what: &str, minutes_ago: i64) -> Job {
    Job {
        id: id.into(),
        kind,
        what: what.into(),
        since: crate::conversations::now_ms() - minutes_ago * 60_000,
        agent: None,
    }
}

/// Tells conversation `id`'s background work, `jobs`, held by one demo process.
fn told(engine: &Engine, id: &str, source: u64, jobs: Vec<Job>) {
    let control: Arc<dyn JobControl> = Arc::new(Demo {
        engine: Arc::downgrade(&engine.inner),
        // Owned: the control keeps the conversation it tells.
        id: id.to_string(),
        source,
        // Cloned: the control keeps the set it stops in.
        jobs: parking_lot::Mutex::new(jobs.clone()),
    });
    engine.inner.jobs_told(id, source, jobs, control);
}

pub(super) fn jobs(engine: &Engine) {
    let folder = engine.paths().data.join("demo-app");
    let _ = std::fs::create_dir_all(&folder);
    // The one with many jobs first: the other, made last, is the one shown.
    let many = engine.create();
    engine.rename(&many.id, "Préparer la démo".into());
    engine.add_folder(&many.id, folder.clone());
    engine.seed(
        &many.id,
        vec![NewMsg::new(
            Kind::User,
            "Lance tout ce qu'il faut pour la démo.",
        )],
    );
    told(
        engine,
        &many.id,
        900_002,
        ["api", "web", "worker", "docs", "db"]
            .iter()
            .enumerate()
            .map(|(k, n)| job(n, JobKind::Command, &format!("npm run {n}"), 5 + k as i64))
            .collect(),
    );
    // A moment apart: the list's order (by time) is the same on every run.
    std::thread::sleep(super::STEP);
    let meta = engine.create();
    engine.rename(&meta.id, "Lancer l'app et suivre les tests".into());
    engine.add_folder(&meta.id, folder);
    let msgs = vec![
        NewMsg::new(
            Kind::User,
            "Lance le serveur de dev et garde les tests en surveillance pendant que je teste.",
        ),
        NewMsg::new(
            Kind::Agent,
            "Le serveur tourne sur http://localhost:5173/ et les tests se relancent à chaque \
             changement : leur sortie est sous le fil.",
        ),
    ];
    engine.seed(&meta.id, msgs);
    told(
        engine,
        &meta.id,
        900_001,
        vec![
            job("dev", JobKind::Command, "npm run dev", 12),
            job("tests", JobKind::Monitor, "npx vitest --watch", 3),
        ],
    );
}
