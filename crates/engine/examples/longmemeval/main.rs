//! longmemeval: a1pa's memory (Smart-Compact) on the LongMemEval-S benchmark, through a Claude
//! account connector (the official Claude Code CLI, the user's own login). Each question runs on a
//! throwaway data folder of its own; nothing of the user's a1pa data or settings is read.
//!
//! Usage:
//!   longmemeval models <runs folder>
//!     the models the account offers (read at rest, no model call) and its windows.
//!   longmemeval run <questions.json> <question id> <runs folder> <results.jsonl>
//!       <reader,reader...> <judge>
//!     one question: its haystack imported as one chat and summarized by the compactor, then for
//!     each reader the question as a turn on that memory and with the whole haystack in the
//!     prompt, each answer graded by the judge with the official prompt. A JSON line per answer
//!     and one per question go to the results.
//!   longmemeval rerun <questions.json> <question id> <runs folder> <first results.jsonl>
//!       <rerun results.jsonl> <reader,reader...> <judge>
//!     the Smart-Compact arm alone, again, on the question's stored conversation and view.
//!
//! The questions file is the selection script's (sessions in date order, the official prompts).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_connectors::{Offer, OfferedModel};
use alpaa_core::{Pick, Provider};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, EngineEvent, Factory, Options, connect};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

mod count;
mod direct;
mod question;
mod rerun;
mod run;
mod watch;

use count::{Counted, Ledger};

/// The connector's id in the bench's settings.
const CLAUDE: &str = "claude";

pub struct Setup {
    pub runs: PathBuf,
    pub results: PathBuf,
    /// The readers, as the account names them (`sonnet`), or a word of their name.
    pub readers: Vec<String>,
    pub judge: String,
}

pub struct Started {
    pub engine: Engine,
    pub events: UnboundedReceiver<EngineEvent>,
    /// The connector's provider, counted, for the calls made outside a conversation.
    pub provider: Arc<dyn Provider>,
}

/// An engine on `root`'s data folder, with one Claude account connector on the user's default
/// Claude Code login, every call counted in `ledger`.
pub fn start(root: &Path, ledger: &Arc<Ledger>) -> Result<Started, String> {
    let real = connect::factory(false);
    // Shared with the factory, which the engine keeps.
    let counted = Arc::clone(ledger);
    let factory: Factory = Arc::new(move |c, p| {
        real(c, p).map(|inner| {
            Arc::new(Counted {
                inner,
                ledger: Arc::clone(&counted),
            }) as Arc<dyn Provider>
        })
    });
    let paths = Paths::in_dir(root);
    let (engine, events) = Engine::start(Options {
        paths: paths.clone(),
        // Shared: the engine builds its providers with it, the bench its own.
        factory: Arc::clone(&factory),
        pricer: connect::pricer(),
        features: Default::default(),
    })
    .map_err(|e| format!("the engine: {e}"))?;
    // The bench weighs a1pa's summaries against the whole history: they are off by default
    // (docs/MEMORY.md §9 bis), on here.
    engine.set_smart_compact(true);
    // The user's own Claude Code folder: this bench runs on their real account, by hand.
    let dir = connect::default_account_dir(ConnectorKind::AnthropicAccount, &Paths::detect())
        .ok_or("no home folder")?;
    let config = ConnectorConfig {
        id: CLAUDE.into(),
        kind: ConnectorKind::AnthropicAccount,
        name: "Claude".into(),
        key: None,
        base_url: None,
        config_dir: Some(dir),
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    };
    if !engine.connectors().iter().any(|c| c.config.id == CLAUDE) {
        // Cloned: the engine keeps the settings, the bench builds its provider from them.
        engine.add_connector(config.clone());
    }
    let build = alpaa_engine::Build {
        paths: &paths,
        long_cache: false,
    };
    let provider = factory(&config, &build).ok_or("no provider for the account")?;
    Ok(Started {
        engine,
        events,
        provider,
    })
}

/// What the account offers, read at rest as the app reads it (one short CLI, no model call).
pub fn offer(engine: &Engine) -> Result<Arc<Offer>, String> {
    engine.read_plans(connect::plan_reader());
    engine.check_accounts();
    engine.read_usage();
    let until = Instant::now() + Duration::from_secs(120);
    loop {
        if let Some(o) = engine.offer(CLAUDE).filter(|o| !o.models.is_empty()) {
            return Ok(o);
        }
        if Instant::now() > until {
            return Err("the account told no models".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The account's windows now (read again if they are a few minutes old).
pub fn windows(engine: &Engine) -> Value {
    engine.read_usage();
    std::thread::sleep(Duration::from_secs(15));
    engine
        .connectors()
        .into_iter()
        .find(|c| c.config.id == CLAUDE)
        .map_or(Value::Null, |c| {
            json!({ "windows": c.usage.windows, "limited": c.limited,
                "limited_models": c.limited_models, "plan": c.usage.plan })
        })
}

/// The model of the offer that `name` names: its id, else a word of its name.
fn find<'a>(offer: &'a Offer, name: &str) -> Option<&'a OfferedModel> {
    let low = name.to_lowercase();
    offer.models.iter().find(|m| m.id == name).or_else(|| {
        offer
            .models
            .iter()
            .find(|m| m.name.to_lowercase().contains(&low))
    })
}

/// A model at its own default effort, as a conversation sends it.
fn at_default(m: &OfferedModel) -> Pick {
    let effort = m.default_effort.clone().or_else(|| {
        (!m.efforts.is_empty()).then(|| {
            // The catalog's default for the account's models.
            "medium".to_string()
        })
    });
    Pick {
        connector: CLAUDE.into(),
        // Owned: the pick names the model.
        model: m.id.clone(),
        effort,
        speed: None,
    }
}

pub fn readers(names: &[String], offer: &Offer) -> Result<Vec<run::Reader>, String> {
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        match find(offer, name) {
            Some(m) => out.push(run::Reader {
                // Copied: the results name the reader as asked.
                name: name.clone(),
                pick: at_default(m),
            }),
            None => println!("reader {name}: the account offers no such model, skipped"),
        }
    }
    if out.is_empty() {
        return Err("no reader".into());
    }
    Ok(out)
}

/// The judge, at its lowest effort: a yes or a no.
pub fn judge_pick(name: &str, offer: &Offer) -> Result<Pick, String> {
    let m = find(offer, name).ok_or_else(|| format!("judge {name}: not offered"))?;
    let mut pick = at_default(m);
    if let Some(low) = m.efforts.first() {
        // Copied: the pick owns its effort.
        pick.effort = Some(low.clone());
    }
    Ok(pick)
}

fn models(runs: &Path) -> Result<(), String> {
    let root = runs.join("models");
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(|e| e.to_string())?;
    }
    let ledger = Arc::new(Ledger::default());
    let started = start(&root, &ledger)?;
    let offer = offer(&started.engine)?;
    for m in &offer.models {
        println!(
            "{:<24} {:<28} {:<24} efforts {:?} default {:?} speeds {}",
            m.id,
            m.model,
            m.name,
            m.efforts,
            m.default_effort,
            m.speeds.len()
        );
    }
    println!("{}", windows(&started.engine));
    started.engine.shutdown();
    Ok(())
}

/// The questions file's question `id`, checked.
fn question(path: &str, id: &str) -> Result<question::Question, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let qs: Vec<question::Question> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let q = qs
        .into_iter()
        .find(|q| q.question_id == id)
        .ok_or_else(|| format!("no question {id}"))?;
    q.check()?;
    Ok(q)
}

fn setup(runs: &str, results: &str, readers: &str, judge: &str) -> Setup {
    Setup {
        runs: PathBuf::from(runs),
        results: PathBuf::from(results),
        // Owned: the readers' names, a few words.
        readers: readers.split(',').map(str::to_string).collect(),
        judge: judge.to_string(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("models") if args.len() == 2 => models(Path::new(&args[1])),
        Some("run") if args.len() == 7 => question(&args[1], &args[2])
            .and_then(|q| run::run(&setup(&args[3], &args[4], &args[5], &args[6]), &q)),
        Some("rerun") if args.len() == 8 => question(&args[1], &args[2]).and_then(|q| {
            let s = setup(&args[3], &args[5], &args[6], &args[7]);
            rerun::rerun(&s, &q, Path::new(&args[4]), Path::new(&args[5]))
        }),
        _ => {
            eprintln!(
                "usage: longmemeval models <runs> | run <questions.json> <id> <runs> \
                 <results.jsonl> <readers> <judge> | rerun <questions.json> <id> <runs> \
                 <first.jsonl> <rerun.jsonl> <readers> <judge>"
            );
            std::process::exit(2);
        }
    };
    if let Err(e) = done {
        eprintln!("longmemeval: {e}");
        std::process::exit(1);
    }
}
