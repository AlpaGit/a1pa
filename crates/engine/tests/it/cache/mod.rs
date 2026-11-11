//! The prompt cache over a long chat (docs/MEMORY.md §6, §12.2): the real engine, memory and
//! single flight against a fake Anthropic that caches by its rules, in simulated time. An entry is
//! written only at a mark, keyed by the prefix up to it, and served once its writer's response
//! began; a request reads the longest entry served within `LOOKBACK` blocks of each of its marks;
//! entries live `TTL` past their last use. Each tool step of a turn is a request, adding a zoom
//! and the summary lines it gives (about 480 bytes); a compaction's task, never in a cache, is
//! not counted. The compactor writes dense lines, near the limit, as a real one does.
//!
//! Calls take as long as real ones (`FIRST` to their first byte, 3 to 9 s in all), so a turn's
//! compactions overlap as they do in production, and each request first waits its turn in the
//! connectors' single flight, as an API connector's does. Simulated time needs the
//! current-thread runtime. On a real clock compressed a thousandfold (the ignored test below),
//! production's four threads read as much as one (95.9 % on average over four runs each); that
//! clock reads about 0.3 points less than simulated time, the engine's own milliseconds becoming
//! simulated seconds (compressed a hundredfold, 96.1 to 96.4 %).
//!
//! What the turns read depends on how much each tool step adds: a step adding a few kilobytes of
//! output (a file read) is written once, as it must be, and they read under 98 %.

mod chat;
mod fake;

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Pick, Provider};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Options, TurnState};
use alpaa_memory::prompt::Features;
use tokio::time::Instant;

use crate::common::shut_down;
use chat::{Turn, recorded, synthetic, with_pauses};
use fake::{Anthropic, Fake, Plan, Use};

/// What a chat's turns and compactions read from the cache; the most compactions in flight at
/// once; the requests single flight held behind a leader, and the longest hold.
struct Measured {
    turns: Use,
    compactions: Use,
    reviews: Use,
    /// The turns of a goal working on its own (`Goal::Rounds`).
    rounds: Use,
    peak: usize,
    held: usize,
    longest: Duration,
    /// Compactions that came while the chat rested past the cache's life, more than a minute
    /// after its last turn ended: what a summary started at rest could still have run.
    resting: usize,
}

/// Plays `chat` through the real engine against the fake, each turn at its time, on a clock
/// running `scale` times simulated time.
async fn play(chat: Vec<Turn>, scale: u32, goal: Goal) -> Measured {
    let rounds = match goal {
        Goal::Rounds(n) => n,
        _ => 0,
    };
    let goal = goal == Goal::EveryTurn;
    let dir = tempfile::tempdir().unwrap();
    let fake = Anthropic::new(scale);
    let f = fake.clone();
    let factory: alpaa_engine::Factory = Arc::new(move |_: &ConnectorConfig, _: &Paths| {
        Some(Arc::new(Fake(f.clone())) as Arc<dyn Provider>)
    });
    // Never the machine's home: nothing of the user's is scanned or imported.
    alpaa_engine::import::tests_home(&Paths::in_dir(dir.path()).data, None);
    // No machine stops in a test: a flush to the disk itself only costs time.
    alpaa_engine::tests_without_disk_flush();
    let (engine, mut rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    // The search index plays no part in what is measured here; kept, it would write some forty
    // megabytes of real disk over the chat's simulated hours.
    engine.tests_without_search_index();
    engine.add_connector(ConnectorConfig {
        id: "a".into(),
        kind: ConnectorKind::AnthropicApi,
        name: "a".into(),
        key: Some("k".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "a".into(),
            model: "m".into(),
            effort: None,
            speed: None,
        })
    });
    let meta = engine.create();
    // A turn that never ends fails the test: at once in simulated time.
    let patience = fake
        .time(Duration::from_secs(3_600))
        .max(Duration::from_secs(60));
    let mut ended = Instant::now();
    // The rests past the cache's life: from a minute after a turn ended to the next one.
    let mut rests = Vec::new();
    for (k, turn) in chat.into_iter().enumerate() {
        let at = (ended + fake.time(turn.gap)).max(Instant::now());
        if turn.gap >= fake::TTL {
            rests.push((ended + fake.time(Duration::from_secs(60)), at));
        }
        tokio::time::sleep_until(at).await;
        let last = turn.entries.last().map_or(Duration::ZERO, |e| e.0);
        fake.plans.lock().push_back(Plan {
            at,
            entries: turn.entries,
        });
        if goal && k == 0 {
            // A goal of about 500 bytes, set by the user's first message: each turn after it
            // reads its block after the view, and each turn's end is reviewed.
            engine.goal(&meta.id, "keep every test green ".repeat(23));
        } else {
            engine.send(&meta.id, turn.user);
        }
        loop {
            match tokio::time::timeout(patience, rx.recv()).await {
                Ok(Some(EngineEvent::Turn {
                    state: TurnState::Idle,
                    ..
                })) => break,
                Ok(Some(_)) => {}
                other => panic!("turn {k} never ended: {other:?}"),
            }
        }
        ended = at + fake.time(last);
    }
    // A goal working on its own after the chat: relaunch after relaunch, measured apart.
    let before = fake.cache.lock().turns;
    if rounds > 0 {
        fake.rounds
            .store(rounds, std::sync::atomic::Ordering::SeqCst);
        engine.goal(&meta.id, "keep every test green ".repeat(23));
        let blocked = |e: &EngineEvent| {
            matches!(e, EngineEvent::Logged { roots, .. }
                if roots.iter().any(|r| r.text.starts_with("[Goal] Blocked")))
        };
        loop {
            match tokio::time::timeout(patience, rx.recv()).await {
                Ok(Some(e)) if blocked(&e) => break,
                Ok(Some(_)) => {}
                other => panic!("the goal's rounds never ended: {other:?}"),
            }
        }
    }
    let rounds_use = {
        let after = fake.cache.lock().turns;
        Use {
            read: after.read - before.read,
            write: after.write - before.write,
            input: after.input - before.input,
            n: after.n - before.n,
        }
    };
    // The last summaries.
    tokio::time::sleep(
        fake.time(Duration::from_secs(60))
            .max(Duration::from_secs(1)),
    )
    .await;
    shut_down(engine).await;
    let c = fake.cache.lock();
    let print = |what: &str, u: &Use| {
        println!(
            "{what}: {} requests, {:.2} % of the prefix read from the cache (read {} KB, written {} KB, uncached {} KB)",
            u.n,
            100.0 * u.share(),
            u.read / 1000,
            u.write / 1000,
            u.input / 1000
        )
    };
    print("turns", &c.turns);
    print("compactions", &c.compactions);
    if goal || rounds > 0 {
        print("goal reviews", &c.reviews);
    }
    if rounds > 0 {
        print("turns of the goal's rounds", &rounds_use);
    }
    println!("compactions in flight at once: {} at most", c.peak);
    let resting = c
        .compacted_at
        .iter()
        .filter(|t| rests.iter().any(|(from, to)| from <= *t && *t < to))
        .count();
    if !rests.is_empty() {
        println!(
            "rests past the cache's life: {}, compactions that came during them: {resting}",
            rests.len()
        );
    }
    // On a real clock, every request takes some time to enter: only simulated time tells a hold.
    if scale == 1 {
        println!(
            "requests held behind a leader: {}, {:?} at most",
            c.held, c.longest
        );
    }
    Measured {
        turns: c.turns,
        compactions: c.compactions,
        reviews: c.reviews,
        rounds: rounds_use,
        peak: c.peak,
        held: c.held,
        longest: c.longest,
        resting,
    }
}

/// On a runtime with a clock and no I/O driver: nothing here reads a socket, and each step of
/// simulated time then parks without asking the system for I/O.
#[test]
fn turns_and_compactions_read_their_prefix_from_the_cache() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    let m = rt.block_on(play(synthetic(3_000), 1, Goal::None));
    assert!(m.peak > 1, "the compactions never overlapped");
    assert!(
        m.held > 0,
        "single flight never held a request behind its leader"
    );
    assert!(
        m.longest < alpaa_connectors::FLIGHT_WAIT,
        "a request waited out its leader's bound: {:?}",
        m.longest
    );
    assert!(m.turns.share() >= 0.98, "turns: {:.4}", m.turns.share());
    assert!(
        m.compactions.share() >= 0.96,
        "compactions: {:.4}",
        m.compactions.share()
    );
}

/// The same chat on production's four threads and on one, on a real clock compressed a
/// thousandfold (a minute each): `cargo test --workspace --test it -- cache --ignored --nocapture`
#[test]
#[ignore = "a minute on a real clock each, for measures"]
fn on_a_real_clock_four_threads_read_as_much_as_one() {
    let run = |threads: Option<usize>| {
        let rt = match threads {
            Some(n) => tokio::runtime::Builder::new_multi_thread()
                .worker_threads(n)
                .enable_all()
                .build(),
            None => tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build(),
        };
        rt.unwrap()
            .block_on(play(synthetic(3_000), 1_000, Goal::None))
    };
    let one = run(None);
    let four = run(Some(4));
    println!(
        "compactions: one thread {:.2} %, four {:.2} %",
        100.0 * one.compactions.share(),
        100.0 * four.compactions.share()
    );
    // Within what two runs on a real clock differ by (up to 0.3 points).
    assert!(
        four.compactions.share() + 0.003 >= one.compactions.share(),
        "four threads read less than one"
    );
}

/// `A1PA_CORPUS=<JSONL chat folder> cargo test --workspace --release --test it -- cache --ignored --nocapture`
#[tokio::test(start_paused = true)]
#[ignore = "needs a recorded chat in A1PA_CORPUS"]
async fn a_recorded_chat_reads_its_prefix_from_the_cache() {
    let Ok(corpus) = std::env::var("A1PA_CORPUS") else {
        return;
    };
    play(
        recorded(std::path::Path::new(&corpus), 3_000),
        1,
        Goal::None,
    )
    .await;
}

/// The same chat with a goal on from its first message (`alpaa_engine::goal`): its block after
/// every turn's view, and a review at every turn's end (docs/MEMORY.md §12.2, the goal's
/// measure): `cargo test --workspace --test it -- cache_with_a_goal --ignored --nocapture`
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_with_a_goal() {
    let m = play(synthetic(3_000), 1, Goal::EveryTurn).await;
    println!(
        "turns {:.2} %, compactions {:.2} %, reviews {:.2} % ({} reviews)",
        100.0 * m.turns.share(),
        100.0 * m.compactions.share(),
        100.0 * m.reviews.share(),
        m.reviews.n
    );
    // The goal working on its own after the chat: 300 relaunches in a row.
    let m = play(synthetic(3_000), 1, Goal::Rounds(300)).await;
    println!(
        "rounds: their turns {:.2} % ({} requests), compactions {:.2} %, reviews {:.2} % ({} reviews)",
        100.0 * m.rounds.share(),
        m.rounds.n,
        100.0 * m.compactions.share(),
        100.0 * m.reviews.share(),
        m.reviews.n
    );
}

/// How a measure plays a goal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    None,
    /// Set by the first message, blocked at each review: every turn reads its block.
    EveryTurn,
    /// Set after the chat, then this many rounds in a row before it is blocked.
    Rounds(usize),
}

/// The same chat with the user away ten minutes after every tenth turn, past the cache's five
/// (docs/MEMORY.md §12.2, item 59 of the checklist): what the next turn reads, and whether any
/// summary was still due while the chat rested, which a summary started just before the cache
/// expires could have run: `cargo test --workspace --test it -- cache_over_rests --ignored --nocapture`
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_over_rests() {
    let chat = with_pauses(synthetic(3_000), 10, Duration::from_secs(600));
    let m = play(chat, 1, Goal::None).await;
    println!(
        "turns {:.2} %, compactions {:.2} %, compactions while resting {}",
        100.0 * m.turns.share(),
        100.0 * m.compactions.share(),
        m.resting
    );
    assert_eq!(
        m.resting, 0,
        "a summary was still due while the chat rested"
    );
}
