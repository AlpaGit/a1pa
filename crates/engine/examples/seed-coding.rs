//! Seeds a throwaway data folder for a live check of a coding conversation from the app: an
//! account connector on a Claude Code config folder, the default pick on it, and one
//! conversation linked to a folder, in Supervised. No model is called here: the app, started on
//! that data folder (`A1PA_DATA`), sends the message and answers the approval.
//!
//! `powershell -File tools/cargo.ps1 run -p engine --example seed-coding -- <data> <folder>
//! <claude config dir> [model]`

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Mode, Pick};
use alpaa_engine::config::{ConnectorConfig, ConnectorKind, Paths};
use alpaa_engine::{Engine, Options};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(data), Some(folder), Some(claude)) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: seed-coding <data> <folder> <claude config dir> [model]");
        std::process::exit(2);
    };
    let model = args.next().unwrap_or_else(|| "haiku".into());
    let (engine, _events) = match Engine::start(Options {
        paths: Paths::in_dir(std::path::Path::new(&data)),
        factory: alpaa_engine::connect::factory(false),
        pricer: Arc::new(|_, _| 0),
        features: Default::default(),
    }) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("could not start the engine: {e}");
            std::process::exit(1);
        }
    };
    engine.add_connector(ConnectorConfig {
        id: "claude".into(),
        kind: ConnectorKind::AnthropicAccount,
        name: "Claude".into(),
        key: None,
        base_url: None,
        config_dir: Some(PathBuf::from(claude)),
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    engine.set_config(|c| {
        c.default_pick = Some(Pick {
            connector: "claude".into(),
            model,
            effort: Some("low".into()),
            speed: None,
        })
    });
    let meta = engine.create_in(vec![PathBuf::from(folder)]);
    engine.set_mode(&meta.id, Some(Mode::Supervised));
    engine.rename(&meta.id, "Live check".into());
    // The settings and the meta are written off the caller's thread.
    std::thread::sleep(Duration::from_secs(2));
    engine.shutdown();
    println!("{}", meta.id);
}
