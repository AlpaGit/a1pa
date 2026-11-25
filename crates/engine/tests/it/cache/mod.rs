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
    play_lasting(chat, scale, goal, fake::TTL).await
}

/// `play`, the provider's entries living `ttl` past their last read.
async fn play_lasting(chat: Vec<Turn>, scale: u32, goal: Goal, ttl: Duration) -> Measured {
    play_on(chat, scale, goal, Anthropic::lasting(scale, ttl)).await
}

/// `play`, against `fake`.
async fn play_on(chat: Vec<Turn>, scale: u32, goal: Goal, fake: Arc<Anthropic>) -> Measured {
    play_on_prompt(chat, scale, goal, fake, None, false).await
}

/// The same real engine, beginning with one fixed version of its tools for a comparison.
async fn play_on_prompt(
    chat: Vec<Turn>,
    scale: u32,
    goal: Goal,
    fake: Arc<Anthropic>,
    began: Option<u8>,
    branch_to_python: bool,
) -> Measured {
    let rounds = match goal {
        Goal::Rounds(n) => n,
        _ => 0,
    };
    let goal = goal == Goal::EveryTurn;
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    if let Some(began) = began {
        let mut m = alpaa_engine::conversations::fresh(
            "cache-measure".into(),
            None,
            None,
            String::new(),
            Vec::new(),
        );
        m.prompt = began;
        m.python_only = began == alpaa_engine::conversations::PYTHON;
        let folder = paths.conversations().join(&m.id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("meta.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    }
    let f = fake.clone();
    let factory: alpaa_engine::Factory =
        Arc::new(move |_: &ConnectorConfig, _: &alpaa_engine::Build| {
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
        });
        // What is measured is a1pa's summaries, off by default (docs/MEMORY.md §9 bis).
        c.smart_compact = Some(true);
    });
    let mut meta = match began {
        Some(_) => engine
            .conversations()
            .into_iter()
            .find(|m| m.id == "cache-measure")
            .unwrap(),
        None => engine.create(),
    };
    // A turn that never ends fails the test: at once in simulated time.
    let patience = fake
        .time(Duration::from_secs(3_600))
        .max(Duration::from_secs(60));
    let mut ended = Instant::now();
    // The rests past the cache's life: from a minute after a turn ended to the next one.
    let mut rests = Vec::new();
    let halfway = chat.len() / 2;
    for (k, turn) in chat.into_iter().enumerate() {
        if branch_to_python && k == halfway {
            meta = engine
                .continue_with_python(&meta.id, true)
                .expect("continue the open chat in a Python branch");
        }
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
        // Its events until it ends, `patience` apart at most, and ten times as much past its
        // planned end in all (simulated time): a stream of events that never ends fails too.
        let deadline = at + fake.time(last) + patience * 10;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match tokio::time::timeout(patience.min(left), rx.recv()).await {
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
        // As a turn's, for each round and ten more in all.
        let deadline = Instant::now() + patience * (rounds as u32 + 10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match tokio::time::timeout(patience.min(left), rx.recv()).await {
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

/// The same chat with its pauses, the cache kept an hour rather than five minutes (the longer
/// cache, docs/CONNECTORS.md §6.20, a deviation of docs/MEMORY.md §6): what the turns and the
/// compactions read, and what their prefixes cost, a write of an hour at twice the input and one
/// of five minutes at 1.25 times, a read at 0.05 of the input (claude-opus-5-5,
/// claude-sonnet-5-5) or 0.1 (claude-haiku-5-5), platform.claude.com, pricing, read 2026-11-12:
/// `cargo test --workspace --test it -- cache_kept_an_hour --ignored --nocapture`
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_kept_an_hour() {
    let prices = Prices {
        reads: &[0.05, 0.1],
        short: 1.25,
        long: 2.0,
    };
    let pauses = [Duration::from_secs(600)];
    kept_longer(fake::TTL, Duration::from_secs(3_600), prices, &pauses).await;
}

/// OpenAI's twelve hours against its thirty minutes, measured the same way (on the same fake
/// provider, whose marks are Anthropic's: OpenAI's implicit cache reads at least as much), and
/// with longer pauses: a read at 0.05 of the input (gpt-6.1-sol, gpt-6.1-terra) or 0.1
/// (gpt-6-astra, gpt-6-luna), a write at 1.25 for thirty minutes and 2.5 for twelve hours
/// (developers.openai.com, prompt caching and pricing, read 2026-11-12):
/// `cargo test --workspace --test it -- cache_kept_twelve_hours --ignored --nocapture`
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_kept_twelve_hours() {
    let prices = Prices {
        reads: &[0.05, 0.1],
        short: 1.25,
        long: 2.5,
    };
    let pauses = [600, 2_700, 7_200].map(Duration::from_secs);
    kept_longer(
        Duration::from_secs(1_800),
        Duration::from_secs(43_200),
        prices,
        &pauses,
    )
    .await;
}

/// Version 13 against 14, the exact old and new tool lists counted in the request's prefix.
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_with_subagent_end() {
    let bytes = |end| {
        serde_json::to_vec(&alpaa_engine::subchats::prompt::specs_with_end(true, end)
        .iter().map(|t| serde_json::json!({ "name": t.name, "description": t.description, "input_schema": t.schema }))
        .collect::<Vec<_>>()).unwrap().len()
    };
    println!(
        "stop_chat end definition: {} additional bytes",
        bytes(true) - bytes(false)
    );
    let mut runs = Vec::new();
    for began in [13, 14] {
        let fake = Anthropic::with_tools(1, fake::TTL, true);
        runs.push(play_on_prompt(synthetic(3_000), 1, Goal::None, fake, Some(began), false).await);
    }
    for (what, before, after) in [
        ("turns", runs[0].turns, runs[1].turns),
        ("compactions", runs[0].compactions, runs[1].compactions),
    ] {
        println!(
            "{what}: {:.4} % before, {:.4} % after; prefix cost {:.6} times (read 0.1, write 1.25)",
            before.share() * 100.0,
            after.share() * 100.0,
            after.cost(0.1, 1.25) / before.cost(0.1, 1.25)
        );
    }
}

/// Version 16 against 17 (`show_image`), the exact old and new tool lists counted in the
/// request's prefix.
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_with_show_image() {
    let spec = alpaa_engine::show_image::spec();
    let bytes = serde_json::to_vec(&serde_json::json!({ "name": spec.name, "description": spec.description, "input_schema": spec.schema }))
        .unwrap()
        .len();
    println!("show_image definition: {bytes} bytes");
    let mut runs = Vec::new();
    for began in [16, alpaa_engine::conversations::SHOW_IMAGE] {
        let fake = Anthropic::with_tools(1, fake::TTL, true);
        runs.push(play_on_prompt(synthetic(3_000), 1, Goal::None, fake, Some(began), false).await);
    }
    for (what, before, after) in [
        ("turns", runs[0].turns, runs[1].turns),
        ("compactions", runs[0].compactions, runs[1].compactions),
    ] {
        println!(
            "{what}: {:.4} % before, {:.4} % after; prefix cost {:.6} times (read 0.1, write 1.25)",
            before.share() * 100.0,
            after.share() * 100.0,
            after.cost(0.1, 1.25) / before.cost(0.1, 1.25)
        );
    }
}

/// Same synthetic tasks and actual tool definitions: normal harness versus Python-only.
#[tokio::test(start_paused = true)]
#[ignore = "a measure, run by hand"]
async fn cache_with_python_only() {
    let mut runs = Vec::new();
    for began in [14, alpaa_engine::conversations::PYTHON] {
        let fake = Anthropic::with_tools(1, fake::TTL, true);
        runs.push(play_on_prompt(synthetic(3_000), 1, Goal::None, fake, Some(began), false).await);
    }
    let tools = alpaa_engine::python::specs();
    let bytes = serde_json::to_vec(&tools.iter().map(|t| serde_json::json!({"name":t.name,"description":t.description,"input_schema":t.schema})).collect::<Vec<_>>()).unwrap().len();
    println!("Python tool definitions: {bytes} UTF-8 bytes");
    for (what, before, after) in [
        ("turns", runs[0].turns, runs[1].turns),
        ("compactions", runs[0].compactions, runs[1].compactions),
    ] {
        println!(
            "Python {what}: {:.4}% normal, {:.4}% Python; read {}, write {}, input {}, requests {}; prefix cost {:.6} times (read0.1, write1.25)",
            before.share() * 100.0,
            after.share() * 100.0,
            after.read,
            after.write,
            after.input,
            after.n,
            after.cost(0.1, 1.25) / before.cost(0.1, 1.25)
        );
        assert!(after.share() >= if what == "turns" { 0.98 } else { 0.96 });
    }
    let fake = Anthropic::with_tools(1, fake::TTL, true);
    let branched = play_on_prompt(synthetic(3_000), 1, Goal::None, fake, Some(14), true).await;
    println!(
        "Python branch halfway: turns {:.4}%, compactions {:.4}%, turn read {}, write {}, input {}",
        branched.turns.share() * 100.0,
        branched.compactions.share() * 100.0,
        branched.turns.read,
        branched.turns.write,
        branched.turns.input
    );
    assert!(branched.turns.share() >= 0.98 && branched.compactions.share() >= 0.96);
}

/// What a prefix costs on a provider, in units of an uncached byte.
struct Prices {
    /// A read, as each model of the provider prices it.
    reads: &'static [f64],
    /// A write of the shorter life.
    short: f64,
    /// A write of the longer life.
    long: f64,
}

/// The synthetic chat played with each pause one turn in ten, and without, the cache living
/// `short` then `long`: what the turns and the compactions read, and what their prefixes cost.
async fn kept_longer(short: Duration, long: Duration, prices: Prices, pauses: &[Duration]) {
    let rests = pauses.iter().map(|p| Some(*p)).chain([None]);
    for pause in rests {
        // The same chat played twice, once per life of the cache.
        let chat = || match pause {
            Some(p) => with_pauses(synthetic(3_000), 10, p),
            None => synthetic(3_000),
        };
        let s = play_lasting(chat(), 1, Goal::None, short).await;
        let l = play_lasting(chat(), 1, Goal::None, long).await;
        let when = match pause {
            Some(p) => format!("with a pause of {} min every ten turns", p.as_secs() / 60),
            None => "without pauses".to_string(),
        };
        for (what, a, b) in [
            ("turns", s.turns, l.turns),
            ("compactions", s.compactions, l.compactions),
        ] {
            let costs: Vec<String> = prices
                .reads
                .iter()
                .map(|&read| {
                    let times = b.cost(read, prices.long) / a.cost(read, prices.short);
                    format!("{times:.3} times as much (a read at {read})")
                })
                .collect();
            println!(
                "{when}, {what}: {:.2} % read from the cache for {} min, {:.2} % for {} min; the prefixes cost {}",
                100.0 * a.share(),
                short.as_secs() / 60,
                100.0 * b.share(),
                long.as_secs() / 60,
                costs.join(", ")
            );
        }
    }
}
